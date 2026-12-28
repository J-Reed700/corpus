//! What is read off a running process, and how readings are put together.

use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

use crate::Res;

/// Times one piece of work, on the clock and in processor time.
///
/// The clock says what a user waits for, and grows when the machine is busy
/// with something else. Processor time is the work this process did, on all its
/// threads, and hardly moves with what else runs.
#[derive(Clone, Copy)]
pub struct Stopwatch {
    started: Instant,
    processor: Option<Duration>,
}

pub struct Took {
    clock: Duration,
    processor: Option<Duration>,
}

impl Stopwatch {
    pub fn start() -> Self {
        Self {
            started: Instant::now(),
            processor: processor_time(),
        }
    }

    pub fn read(&self) -> Took {
        Took {
            clock: self.started.elapsed(),
            processor: processor_time()
                .zip(self.processor)
                .map(|(now, then)| now.saturating_sub(then)),
        }
    }
}

impl Took {
    pub fn seconds(&self) -> f64 {
        self.clock.as_secs_f64()
    }
}

#[cfg(unix)]
fn processor_time() -> Option<Duration> {
    let time = rustix::time::clock_gettime(rustix::time::ClockId::ProcessCPUTime);
    Duration::try_from(time).ok()
}

/// Windows keeps no such clock that safe code can read; its reports leave
/// processor time out.
#[cfg(not(unix))]
fn processor_time() -> Option<Duration> {
    None
}

/// Named readings, in the order they were taken.
#[derive(Default)]
pub struct Report(Map<String, Value>);

impl Report {
    pub fn value(&mut self, name: &str, value: f64) {
        self.0.insert(name.to_owned(), json!(value));
    }

    pub fn took(&mut self, name: &str, took: &Took) {
        self.value(&format!("{name}_ms"), milliseconds(took.clock));
        if let Some(processor) = took.processor {
            self.value(&format!("{name}_processor_ms"), milliseconds(processor));
        }
    }

    /// The same work done many times: the middle, and what one in twenty
    /// exceeds.
    pub fn repeated(&mut self, name: &str, took: &[Took]) {
        let mut clock = clock_ms(took);
        self.value(&format!("{name}_p50_ms"), percentile(&mut clock, 50));
        self.value(&format!("{name}_p95_ms"), percentile(&mut clock, 95));
        let mut processor = processor_ms(took);
        if !processor.is_empty() {
            let middle = percentile(&mut processor, 50);
            self.value(&format!("{name}_p50_processor_ms"), middle);
        }
    }

    pub fn finish(self) -> Value {
        Value::Object(self.0)
    }
}

pub fn clock_ms(took: &[Took]) -> Vec<f64> {
    took.iter().map(|one| milliseconds(one.clock)).collect()
}

pub fn processor_ms(took: &[Took]) -> Vec<f64> {
    took.iter()
        .filter_map(|one| one.processor.map(milliseconds))
        .collect()
}

fn milliseconds(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1_000.0
}

fn mebibytes(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

pub fn file_mib(path: &Path) -> Res<f64> {
    Ok(mebibytes(std::fs::metadata(path)?.len()))
}

/// The memory this process holds now.
pub fn memory_mib() -> Res<f64> {
    let process = sysinfo::Pid::from_u32(std::process::id());
    let mut system = sysinfo::System::new();
    system.refresh_process(process);
    let process = system
        .process(process)
        .ok_or("the system does not report this process's memory")?;
    Ok(mebibytes(process.memory()))
}

/// The value `percent` of the way up, by nearest rank.
fn percentile(values: &mut [f64], percent: usize) -> f64 {
    values.sort_by(f64::total_cmp);
    let rank = (values.len() * percent).div_ceil(100).max(1);
    values.get(rank - 1).copied().unwrap_or(f64::NAN)
}

/// The middle value, with the lowest and highest beside it: a middle whose
/// extremes are far apart came from a busy machine.
pub fn spread(mut values: Vec<f64>) -> Value {
    let rounded = |value: f64| (value * 100.0).round() / 100.0;
    json!({
        "p50": rounded(percentile(&mut values, 50)),
        "min": rounded(percentile(&mut values, 0)),
        "max": rounded(percentile(&mut values, 100)),
    })
}
