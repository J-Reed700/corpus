//! Always-on local in-memory latency ring & quantile recorder.
//!
//! Tracks recent microsecond latency distributions (p50, p95, p99, mean, min,
//! max) for write turns, IPC commands, durable jobs, search queries, and LLM
//! requests with zero external network egress and strictly bounded O(1) memory.

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::Serialize;
use tracing::span::{Attributes, Id};
use tracing::{Metadata, Subscriber};
use tracing_subscriber::layer::Context;
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::Layer;

/// Fixed rolling-window ring capacity per metric series.
///
/// Physical memory bound: 1,024 `u64` samples = 8 KiB per series (~40 KiB total
/// across all 5 categories), keeping always-on diagnostics constant-memory even
/// over multi-week desktop sessions while providing accurate p95/p99 quantiles.
pub const DEFAULT_RING_CAPACITY: usize = 1024;

/// Tracked hot-path latency categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MetricCategory {
    WriteTurn,
    Ipc,
    Job,
    Search,
    Llm,
}

/// Point-in-time latency quantile summary for one category.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeriesSnapshot {
    /// Number of samples currently retained in the rolling ring window.
    pub sample_count: usize,
    /// Monotonic total observations recorded since startup.
    pub total_count: u64,
    /// Monotonic error count recorded since startup.
    pub error_count: u64,
    pub min_us: u64,
    pub mean_us: f64,
    pub p50_us: u64,
    pub p95_us: u64,
    pub p99_us: u64,
    pub max_us: u64,
}

/// Point-in-time snapshot across all always-on local latency series.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalMetricsSnapshot {
    pub uptime_seconds: u64,
    pub write_turn: SeriesSnapshot,
    pub ipc: SeriesSnapshot,
    pub job: SeriesSnapshot,
    pub search: SeriesSnapshot,
    pub llm: SeriesSnapshot,
}

struct RingBuffer {
    samples: Vec<u64>,
    capacity: usize,
    write_idx: usize,
    total_count: u64,
    error_count: u64,
}

impl RingBuffer {
    fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            samples: Vec::with_capacity(cap),
            capacity: cap,
            write_idx: 0,
            total_count: 0,
            error_count: 0,
        }
    }

    fn record_us(&mut self, duration_us: u64) {
        self.total_count = self.total_count.saturating_add(1);
        if self.samples.len() < self.capacity {
            self.samples.push(duration_us);
            self.write_idx = self.samples.len() % self.capacity;
        } else {
            if let Some(slot) = self.samples.get_mut(self.write_idx) {
                *slot = duration_us;
            }
            self.write_idx = (self.write_idx + 1) % self.capacity;
        }
    }

    fn record_error(&mut self) {
        self.error_count = self.error_count.saturating_add(1);
    }

    fn snapshot(&self) -> SeriesSnapshot {
        if self.samples.is_empty() {
            return SeriesSnapshot {
                sample_count: 0,
                total_count: self.total_count,
                error_count: self.error_count,
                ..SeriesSnapshot::default()
            };
        }
        let mut sorted = self.samples.clone();
        sorted.sort_unstable();
        let len = sorted.len();
        let sum: u128 = sorted.iter().map(|&v| u128::from(v)).sum();
        let min_us = sorted.first().copied().unwrap_or(0);
        let max_us = sorted.last().copied().unwrap_or(0);
        SeriesSnapshot {
            sample_count: len,
            total_count: self.total_count,
            error_count: self.error_count,
            min_us,
            mean_us: sum as f64 / len as f64,
            p50_us: nearest_rank_quantile(&sorted, 50),
            p95_us: nearest_rank_quantile(&sorted, 95),
            p99_us: nearest_rank_quantile(&sorted, 99),
            max_us,
        }
    }
}

/// Nearest-rank percentile over a non-empty sorted slice (`percentile` in `1..=100`).
fn nearest_rank_quantile(sorted: &[u64], percentile: usize) -> u64 {
    let n = sorted.len();
    if n == 0 {
        return 0;
    }
    // ceil(p / 100 * n), converted to 0-based index.
    let rank = (percentile.saturating_mul(n)).div_ceil(100);
    let idx = rank.saturating_sub(1).min(n.saturating_sub(1));
    sorted.get(idx).copied().unwrap_or(0)
}

/// Always-on local latency ring across core Sourcework execution paths.
pub struct LocalMetricsRing {
    start_time: Instant,
    write_turn: Mutex<RingBuffer>,
    ipc: Mutex<RingBuffer>,
    job: Mutex<RingBuffer>,
    search: Mutex<RingBuffer>,
    llm: Mutex<RingBuffer>,
}

impl Default for LocalMetricsRing {
    fn default() -> Self {
        Self::new()
    }
}

impl LocalMetricsRing {
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_RING_CAPACITY)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            start_time: Instant::now(),
            write_turn: Mutex::new(RingBuffer::new(capacity)),
            ipc: Mutex::new(RingBuffer::new(capacity)),
            job: Mutex::new(RingBuffer::new(capacity)),
            search: Mutex::new(RingBuffer::new(capacity)),
            llm: Mutex::new(RingBuffer::new(capacity)),
        }
    }

    fn series(&self, category: MetricCategory) -> &Mutex<RingBuffer> {
        match category {
            MetricCategory::WriteTurn => &self.write_turn,
            MetricCategory::Ipc => &self.ipc,
            MetricCategory::Job => &self.job,
            MetricCategory::Search => &self.search,
            MetricCategory::Llm => &self.llm,
        }
    }

    /// Record a duration sample for `category`.
    pub fn record(&self, category: MetricCategory, duration: Duration) {
        let us = u64::try_from(duration.as_micros()).unwrap_or(u64::MAX);
        self.record_us(category, us);
    }

    /// Record an explicit microsecond sample for `category`.
    pub fn record_us(&self, category: MetricCategory, duration_us: u64) {
        self.series(category).lock().record_us(duration_us);
    }

    /// Increment the error counter for `category`.
    pub fn record_error(&self, category: MetricCategory) {
        self.series(category).lock().record_error();
    }

    /// Produce a consistent quantile snapshot across all tracked categories.
    pub fn snapshot(&self) -> LocalMetricsSnapshot {
        LocalMetricsSnapshot {
            uptime_seconds: self.start_time.elapsed().as_secs(),
            write_turn: self.write_turn.lock().snapshot(),
            ipc: self.ipc.lock().snapshot(),
            job: self.job.lock().snapshot(),
            search: self.search.lock().snapshot(),
            llm: self.llm.lock().snapshot(),
        }
    }
}

/// Returns the process-wide always-on local metrics ring.
pub fn local_metrics_ring() -> &'static Arc<LocalMetricsRing> {
    // global-state: process-wide in-memory latency ring populated by the
    // tracing subscriber layer and observability recorders with zero network egress.
    static RING: OnceLock<Arc<LocalMetricsRing>> = OnceLock::new();
    RING.get_or_init(|| Arc::new(LocalMetricsRing::new()))
}

/// Build a [`LocalMetricsLayer`] connected to the process-wide [`local_metrics_ring`].
pub fn local_metrics_layer() -> LocalMetricsLayer {
    LocalMetricsLayer::new(Arc::clone(local_metrics_ring()))
}

/// `tracing_subscriber` layer that records span wall-clock durations into a
/// [`LocalMetricsRing`] without allocating or sending network traffic.
#[derive(Clone)]
pub struct LocalMetricsLayer {
    ring: Arc<LocalMetricsRing>,
}

impl LocalMetricsLayer {
    pub fn new(ring: Arc<LocalMetricsRing>) -> Self {
        Self { ring }
    }
}

#[derive(Clone, Copy)]
struct SpanTiming {
    started_at: Instant,
    category: MetricCategory,
}

fn classify_span(meta: &Metadata<'_>) -> Option<MetricCategory> {
    let name = meta.name();
    let target = meta.target();

    if name.contains("write_turn")
        || name.contains("write_tx")
        || target.contains("write_turns")
        || target.contains("persistence::write")
    {
        return Some(MetricCategory::WriteTurn);
    }
    if name.starts_with("ipc")
        || target.contains("::commands")
        || target.ends_with("::plugin")
        || target.contains("::plugin::")
    {
        return Some(MetricCategory::Ipc);
    }
    if name.contains("job") || target.contains("sourcework_runtime::jobs") {
        return Some(MetricCategory::Job);
    }
    if name.contains("search")
        || target.contains("features::search")
        || target.contains("sourcework_chat::search")
    {
        return Some(MetricCategory::Search);
    }
    if name.contains("llm") || target.contains("sourcework_llm") {
        return Some(MetricCategory::Llm);
    }
    None
}

impl<S> Layer<S> for LocalMetricsLayer
where
    S: Subscriber + for<'lookup> LookupSpan<'lookup>,
{
    fn on_new_span(&self, _attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(id) else {
            return;
        };
        let Some(category) = classify_span(span.metadata()) else {
            return;
        };
        span.extensions_mut().insert(SpanTiming {
            started_at: Instant::now(),
            category,
        });
    }

    fn on_close(&self, id: Id, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(&id) else {
            return;
        };
        let timing = span.extensions_mut().remove::<SpanTiming>();
        if let Some(timing) = timing {
            self.ring
                .record(timing.category, timing.started_at.elapsed());
        }
    }
}

/// Emit a compact structured summary of non-empty latency series to the local
/// log on shutdown so stalls and tail latencies are visible without OTLP.
pub fn log_shutdown_summary() {
    let snap = local_metrics_ring().snapshot();
    for (name, series) in [
        ("write_turn", snap.write_turn),
        ("ipc", snap.ipc),
        ("job", snap.job),
        ("search", snap.search),
        ("llm", snap.llm),
    ] {
        if series.total_count > 0 || series.error_count > 0 {
            tracing::info!(
                series = name,
                total_count = series.total_count,
                error_count = series.error_count,
                p50_us = series.p50_us,
                p95_us = series.p95_us,
                p99_us = series.p99_us,
                max_us = series.max_us,
                "Local latency ring summary"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracing_subscriber::layer::SubscriberExt;

    #[test]
    fn computes_exact_quantiles_and_handles_empty_series() {
        let ring = LocalMetricsRing::with_capacity(128);
        let empty = ring.snapshot();
        assert_eq!(empty.write_turn.sample_count, 0);
        assert_eq!(empty.write_turn.total_count, 0);
        assert_eq!(empty.write_turn.p99_us, 0);

        for us in 1..=100u64 {
            ring.record_us(MetricCategory::WriteTurn, us * 10);
        }
        ring.record_error(MetricCategory::WriteTurn);

        let snap = ring.snapshot().write_turn;
        assert_eq!(snap.sample_count, 100);
        assert_eq!(snap.total_count, 100);
        assert_eq!(snap.error_count, 1);
        assert_eq!(snap.min_us, 10);
        assert_eq!(snap.p50_us, 500);
        assert_eq!(snap.p95_us, 950);
        assert_eq!(snap.p99_us, 990);
        assert_eq!(snap.max_us, 1000);
        assert!((snap.mean_us - 505.0).abs() < 1e-6);
    }

    #[test]
    fn circular_ring_overwrites_oldest_samples_while_keeping_total_count() {
        let ring = LocalMetricsRing::with_capacity(8);
        for us in 1..=24u64 {
            ring.record_us(MetricCategory::Ipc, us * 100);
        }

        let snap = ring.snapshot().ipc;
        assert_eq!(snap.sample_count, 8);
        assert_eq!(snap.total_count, 24);
        // Retained window must contain exactly 1700..=2400.
        assert_eq!(snap.min_us, 1700);
        assert_eq!(snap.max_us, 2400);
    }

    #[test]
    fn tracing_layer_records_write_turn_ipc_and_job_spans_without_network() {
        let ring = Arc::new(LocalMetricsRing::with_capacity(64));
        let subscriber =
            tracing_subscriber::registry().with(LocalMetricsLayer::new(Arc::clone(&ring)));

        tracing::subscriber::with_default(subscriber, || {
            tracing::info_span!("write_turn.commit").in_scope(|| {
                std::thread::sleep(Duration::from_millis(1));
            });
            tracing::info_span!("ipc.get_documents").in_scope(|| {
                std::thread::sleep(Duration::from_millis(1));
            });
            tracing::info_span!("job.execute").in_scope(|| {
                std::thread::sleep(Duration::from_millis(1));
            });
            tracing::info_span!("unrelated_span").in_scope(|| {});
        });

        let snap = ring.snapshot();
        assert_eq!(snap.write_turn.total_count, 1);
        assert!(snap.write_turn.max_us >= 500);
        assert_eq!(snap.ipc.total_count, 1);
        assert_eq!(snap.job.total_count, 1);
        assert_eq!(snap.search.total_count, 0);
        assert_eq!(snap.llm.total_count, 0);
    }

    #[test]
    fn concurrent_recording_preserves_exact_counts() {
        let ring = Arc::new(LocalMetricsRing::with_capacity(64));
        let mut threads = Vec::new();
        for t in 0..4u64 {
            let ring = Arc::clone(&ring);
            threads.push(std::thread::spawn(move || {
                for i in 0..100u64 {
                    ring.record_us(MetricCategory::Job, (t * 100 + i) + 1);
                }
            }));
        }
        for thread in threads {
            thread.join().unwrap();
        }
        let snap = ring.snapshot().job;
        assert_eq!(snap.total_count, 400);
        assert_eq!(snap.sample_count, 64);
    }
}
