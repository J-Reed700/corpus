//! Concurrent multiplexed stdio-to-Streamable-HTTP bridge.

use std::collections::HashMap;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use reqwest::header::{HeaderValue, ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use reqwest::{redirect, Client};
use serde_json::Value;
use thiserror::Error;
use tokio::io::{AsyncBufRead, AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, Semaphore};
use tokio::task::{AbortHandle, JoinSet};
use url::Url;
use zeroize::Zeroizing;

use crate::framing::{
    extract_cancelled_request_id, extract_negotiated_protocol_version, extract_request_id,
    extract_response_json_lines, is_initialize_request, jsonrpc_error_line, read_bounded_line,
    FrameError, MAX_STDIN_FRAME_BYTES,
};
use crate::token::BearerToken;

/// Header name defined by MCP Streamable HTTP (`2025-03-26` / `2025-06-18` / `2025-11-25`).
pub const MCP_PROTOCOL_VERSION_HEADER: &str = "MCP-Protocol-Version";

/// Connect timeout for HTTP requests to the hub.
///
/// Protocol/UX bound: fails fast on unreachable hosts or dead tunnels while
/// allowing normal TLS/TCP handshake jitter over WAN or Tailscale links.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Per-request timeout for HTTP requests to the hub.
///
/// Protocol/UX bound: long enough for local embedding and cross-encoder reranking,
/// short enough that a wedged upstream does not hang stdio clients indefinitely.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// TCP and HTTP/2 keepalive probe interval for idle pooled hub connections.
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(30);

/// Maximum wait for an HTTP/2 PING acknowledgment before cycling a dead socket.
const HTTP2_KEEPALIVE_TIMEOUT: Duration = Duration::from_secs(20);

/// Maximum HTTP response body accepted from the hub (8 MiB).
///
/// Memory-safety bound: protects the stdio bridge against unbounded allocations
/// from a misbehaving server or reverse proxy.
pub const MAX_HTTP_RESPONSE_BYTES: usize = 8 * 1024 * 1024;

/// Maximum concurrent in-flight HTTP requests dispatched by the stdio bridge.
///
/// Transport/OS-resource bound: aligned with HTTP/2 concurrent stream budgets
/// (`SETTINGS_MAX_CONCURRENT_STREAMS`) so a bursty or misbehaving stdio client
/// cannot exhaust local sockets or memory while still preventing head-of-line
/// blocking across concurrent tool calls.
pub const MAX_IN_FLIGHT_REQUESTS: usize = 64;

/// Bounded stdout writer queue capacity so a stalled stdio reader exerts
/// backpressure instead of growing memory unboundedly.
const STDOUT_CHANNEL_CAPACITY: usize = 256;

const JSONRPC_PARSE_ERROR: i64 = -32700;
const JSONRPC_INVALID_REQUEST: i64 = -32600;
const JSONRPC_SERVER_ERROR: i64 = -32000;
const JSONRPC_UNAUTHORIZED: i64 = -32001;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpReply {
    pub status: u16,
    pub body: Vec<u8>,
}

#[derive(Debug, Error)]
pub enum TransportError {
    #[error("failed to construct authorization header")]
    InvalidHeader,
    #[error("HTTP request failed: {0}")]
    Http(String),
    #[error("HTTP response exceeded maximum size of {MAX_HTTP_RESPONSE_BYTES} bytes")]
    ResponseTooLarge,
}

#[async_trait]
pub trait HttpPostTransport: Send + Sync {
    async fn post(
        &self,
        url: &Url,
        bearer: &BearerToken,
        protocol_version: Option<&str>,
        body: String,
    ) -> Result<HttpReply, TransportError>;
}

pub struct ReqwestTransport {
    client: Client,
}

impl ReqwestTransport {
    pub fn new(hub_url: &Url) -> Result<Self, reqwest::Error> {
        // Never follow redirects so the bearer token cannot leak to another host.
        let mut builder = Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .tcp_keepalive(KEEPALIVE_INTERVAL)
            .http2_keep_alive_interval(KEEPALIVE_INTERVAL)
            .http2_keep_alive_timeout(HTTP2_KEEPALIVE_TIMEOUT)
            .http2_keep_alive_while_idle(true)
            .redirect(redirect::Policy::none());
        if super::cli::is_loopback_host(hub_url) {
            // Loopback traffic carries the bearer token over plain HTTP on this
            // computer; never route it through an environment proxy.
            builder = builder.no_proxy();
        }
        let client = builder.build()?;
        Ok(Self { client })
    }
}

#[async_trait]
impl HttpPostTransport for ReqwestTransport {
    async fn post(
        &self,
        url: &Url,
        bearer: &BearerToken,
        protocol_version: Option<&str>,
        body: String,
    ) -> Result<HttpReply, TransportError> {
        let raw_auth = Zeroizing::new(format!("Bearer {}", bearer.as_str()));
        let mut auth_value =
            HeaderValue::from_str(&raw_auth).map_err(|_| TransportError::InvalidHeader)?;
        auth_value.set_sensitive(true);

        let mut request = self
            .client
            .post(url.clone())
            .header(AUTHORIZATION, auth_value)
            .header(CONTENT_TYPE, HeaderValue::from_static("application/json"))
            .header(
                ACCEPT,
                HeaderValue::from_static("application/json, text/event-stream"),
            )
            .body(body);

        if let Some(version) = protocol_version {
            let header_value =
                HeaderValue::from_str(version).map_err(|_| TransportError::InvalidHeader)?;
            request = request.header(MCP_PROTOCOL_VERSION_HEADER, header_value);
        }

        let mut response = request
            .send()
            .await
            .map_err(|err| TransportError::Http(err.without_url().to_string()))?;

        let status = response.status().as_u16();
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|err| TransportError::Http(err.without_url().to_string()))?
        {
            if bytes.len().saturating_add(chunk.len()) > MAX_HTTP_RESPONSE_BYTES {
                return Err(TransportError::ResponseTooLarge);
            }
            bytes.extend_from_slice(&chunk);
        }

        Ok(HttpReply {
            status,
            body: bytes,
        })
    }
}

/// Hashable key for matching `notifications/cancelled` `requestId` against
/// active in-flight requests in this stdio session.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum RequestIdKey {
    String(String),
    Signed(i64),
    Unsigned(u64),
    Canonical(String),
}

impl RequestIdKey {
    fn from_json(id: &Value) -> Option<Self> {
        match id {
            Value::String(s) => Some(Self::String(s.clone())),
            Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    Some(Self::Signed(i))
                } else if let Some(u) = n.as_u64() {
                    Some(Self::Unsigned(u))
                } else {
                    Some(Self::Canonical(n.to_string()))
                }
            }
            _ => None,
        }
    }
}

/// Runs the concurrent multiplexed stdio JSON-RPC bridge against any
/// [`HttpPostTransport`].
///
/// `initialize` executes as a handshake barrier so subsequent messages inherit
/// the negotiated `MCP-Protocol-Version` header; all other requests dispatch
/// concurrently on a bounded [`JoinSet`] feeding a single dedicated stdout
/// writer coroutine so a slow tool call never head-of-line blocks fast calls.
pub struct Bridge<T> {
    url: Url,
    bearer: Arc<BearerToken>,
    transport: Arc<T>,
    protocol_version: Option<String>,
}

impl<T: HttpPostTransport + 'static> Bridge<T> {
    pub fn new(url: Url, bearer: BearerToken, transport: T) -> Self {
        Self {
            url,
            bearer: Arc::new(bearer),
            transport: Arc::new(transport),
            protocol_version: None,
        }
    }

    pub async fn run<R, W>(&mut self, reader: &mut R, writer: &mut W) -> io::Result<()>
    where
        R: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let (out_tx, mut out_rx) = mpsc::channel::<String>(STDOUT_CHANNEL_CAPACITY);

        let writer_fut = async move {
            while let Some(line) = out_rx.recv().await {
                write_line(writer, &line).await?;
            }
            Ok::<(), io::Error>(())
        };

        let dispatch_fut = async {
            let semaphore = Arc::new(Semaphore::new(MAX_IN_FLIGHT_REQUESTS));
            let mut join_set: JoinSet<(Option<RequestIdKey>, u64)> = JoinSet::new();
            let mut in_flight: HashMap<RequestIdKey, (u64, AbortHandle)> = HashMap::new();
            let mut next_seq = 0u64;

            loop {
                reap_completed(&mut join_set, &mut in_flight);

                let line = match read_bounded_line(reader, MAX_STDIN_FRAME_BYTES).await {
                    Ok(Some(line)) => line,
                    Ok(None) => break,
                    Err(FrameError::TooLarge { max_bytes }) => {
                        eprintln!(
                            "sourcework-mcp-stdio: dropped oversized stdin frame (>{max_bytes} bytes)"
                        );
                        if out_tx
                            .send(jsonrpc_error_line(
                                None,
                                JSONRPC_INVALID_REQUEST,
                                "request frame exceeded maximum stdio size",
                            ))
                            .await
                            .is_err()
                        {
                            break;
                        }
                        continue;
                    }
                    Err(FrameError::InvalidUtf8(err)) => {
                        eprintln!("sourcework-mcp-stdio: dropped non-UTF-8 stdin frame: {err}");
                        if out_tx
                            .send(jsonrpc_error_line(
                                None,
                                JSONRPC_PARSE_ERROR,
                                "invalid UTF-8 input",
                            ))
                            .await
                            .is_err()
                        {
                            break;
                        }
                        continue;
                    }
                    Err(FrameError::Io(err)) => {
                        join_set.abort_all();
                        while join_set.join_next().await.is_some() {}
                        drop(out_tx);
                        return Err(err);
                    }
                };

                if line.trim().is_empty() {
                    continue;
                }

                let parsed: Value = match serde_json::from_str(&line) {
                    Ok(value) => value,
                    Err(err) => {
                        eprintln!("sourcework-mcp-stdio: invalid JSON-RPC input: {err}");
                        if out_tx
                            .send(jsonrpc_error_line(
                                None,
                                JSONRPC_PARSE_ERROR,
                                "malformed JSON-RPC input",
                            ))
                            .await
                            .is_err()
                        {
                            break;
                        }
                        continue;
                    }
                };

                let id = extract_request_id(&parsed);
                let is_init = is_initialize_request(&parsed);

                if is_init {
                    let (lines, negotiated) = execute_post(
                        self.transport.as_ref(),
                        &self.url,
                        self.bearer.as_ref(),
                        self.protocol_version.as_deref(),
                        line,
                        id,
                        true,
                    )
                    .await;
                    if let Some(version) = negotiated {
                        self.protocol_version = Some(version);
                    }
                    let mut stdout_closed = false;
                    for out_line in lines {
                        if out_tx.send(out_line).await.is_err() {
                            stdout_closed = true;
                            break;
                        }
                    }
                    if stdout_closed {
                        break;
                    }
                    continue;
                }

                // Abort any matching local in-flight HTTP task immediately on
                // `notifications/cancelled`, then still forward the notification
                // to the hub so server-side work stops too.
                if let Some(cancel_id) = extract_cancelled_request_id(&parsed) {
                    if let Some(key) = RequestIdKey::from_json(&cancel_id) {
                        if let Some((_, abort_handle)) = in_flight.remove(&key) {
                            abort_handle.abort();
                        }
                    }
                }

                let permit = loop {
                    tokio::select! {
                        biased;
                        Some(done) = join_set.join_next(), if !join_set.is_empty() => {
                            remove_completed(done, &mut in_flight);
                        }
                        acquired = Arc::clone(&semaphore).acquire_owned() => {
                            match acquired {
                                Ok(permit) => break permit,
                                Err(_) => {
                                    drop(out_tx);
                                    return Ok(());
                                }
                            }
                        }
                    }
                };

                let seq = next_seq;
                next_seq = next_seq.wrapping_add(1);
                let id_key = id.as_ref().and_then(RequestIdKey::from_json);
                let task_key = id_key.clone();

                let transport = Arc::clone(&self.transport);
                let url = self.url.clone();
                let bearer = Arc::clone(&self.bearer);
                let protocol_version = self.protocol_version.clone();
                let task_out = out_tx.clone();

                let abort_handle = join_set.spawn(async move {
                    let _permit = permit;
                    let (lines, _negotiated) = execute_post(
                        transport.as_ref(),
                        &url,
                        bearer.as_ref(),
                        protocol_version.as_deref(),
                        line,
                        id,
                        false,
                    )
                    .await;
                    for out_line in lines {
                        if task_out.send(out_line).await.is_err() {
                            break;
                        }
                    }
                    (task_key, seq)
                });

                if let Some(key) = id_key {
                    in_flight.insert(key, (seq, abort_handle));
                }
            }

            // Drain all remaining in-flight tasks before closing the stdout writer.
            while let Some(done) = join_set.join_next().await {
                remove_completed(done, &mut in_flight);
            }
            drop(out_tx);
            Ok::<(), io::Error>(())
        };

        tokio::try_join!(dispatch_fut, writer_fut)?;
        Ok(())
    }
}

fn reap_completed(
    join_set: &mut JoinSet<(Option<RequestIdKey>, u64)>,
    in_flight: &mut HashMap<RequestIdKey, (u64, AbortHandle)>,
) {
    while let Some(done) = join_set.try_join_next() {
        remove_completed(done, in_flight);
    }
}

fn remove_completed(
    done: Result<(Option<RequestIdKey>, u64), tokio::task::JoinError>,
    in_flight: &mut HashMap<RequestIdKey, (u64, AbortHandle)>,
) {
    if let Ok((Some(key), seq)) = done {
        let matches_seq = in_flight
            .get(&key)
            .is_some_and(|(stored, _)| *stored == seq);
        if matches_seq {
            in_flight.remove(&key);
        }
    }
}

async fn execute_post<T: HttpPostTransport>(
    transport: &T,
    url: &Url,
    bearer: &BearerToken,
    protocol_version: Option<&str>,
    body: String,
    id: Option<Value>,
    is_init: bool,
) -> (Vec<String>, Option<String>) {
    match transport.post(url, bearer, protocol_version, body).await {
        Ok(reply) => format_reply(reply, id, is_init),
        Err(err) => {
            eprintln!("sourcework-mcp-stdio: transport error: {err}");
            let lines = if id.is_some() {
                vec![jsonrpc_error_line(
                    id,
                    JSONRPC_SERVER_ERROR,
                    &format!("failed to reach Sourcework hub: {err}"),
                )]
            } else {
                Vec::new()
            };
            (lines, None)
        }
    }
}

fn format_reply(
    reply: HttpReply,
    id: Option<Value>,
    is_init: bool,
) -> (Vec<String>, Option<String>) {
    match reply.status {
        202 => (Vec::new(), None),
        200 => {
            if reply.body.iter().all(u8::is_ascii_whitespace) {
                if id.is_some() {
                    eprintln!("sourcework-mcp-stdio: hub returned empty HTTP 200 body for request");
                    return (
                        vec![jsonrpc_error_line(
                            id,
                            JSONRPC_SERVER_ERROR,
                            "Sourcework hub returned empty HTTP 200 response",
                        )],
                        None,
                    );
                }
                return (Vec::new(), None);
            }
            match extract_response_json_lines(&reply.body) {
                Ok(lines) => {
                    let negotiated = if is_init {
                        lines
                            .iter()
                            .find_map(|line| extract_negotiated_protocol_version(line.as_bytes()))
                    } else {
                        None
                    };
                    (lines, negotiated)
                }
                Err(err) => {
                    eprintln!("sourcework-mcp-stdio: hub returned invalid JSON: {err}");
                    let lines = if id.is_some() {
                        vec![jsonrpc_error_line(
                            id,
                            JSONRPC_SERVER_ERROR,
                            "Sourcework hub returned invalid JSON",
                        )]
                    } else {
                        Vec::new()
                    };
                    (lines, None)
                }
            }
        }
        401 => {
            eprintln!("sourcework-mcp-stdio: hub rejected bearer token (HTTP 401)");
            let lines = if id.is_some() {
                vec![jsonrpc_error_line(
                    id,
                    JSONRPC_UNAUTHORIZED,
                    "unauthorized: bearer token was rejected by the Sourcework hub",
                )]
            } else {
                Vec::new()
            };
            (lines, None)
        }
        403 => {
            eprintln!("sourcework-mcp-stdio: hub rejected request origin/host (HTTP 403)");
            let lines = if id.is_some() {
                vec![jsonrpc_error_line(
                    id,
                    JSONRPC_SERVER_ERROR,
                    "forbidden: request rejected by hub origin/host policy (HTTP 403)",
                )]
            } else {
                Vec::new()
            };
            (lines, None)
        }
        status => {
            eprintln!("sourcework-mcp-stdio: hub returned unexpected HTTP {status}");
            let lines = if id.is_some() {
                vec![jsonrpc_error_line(
                    id,
                    JSONRPC_SERVER_ERROR,
                    &format!("Sourcework hub returned HTTP {status}"),
                )]
            } else {
                Vec::new()
            };
            (lines, None)
        }
    }
}

async fn write_line<W: AsyncWrite + Unpin>(writer: &mut W, line: &str) -> io::Result<()> {
    writer.write_all(line.as_bytes()).await?;
    writer.flush().await
}

#[cfg(test)]
mod tests;
