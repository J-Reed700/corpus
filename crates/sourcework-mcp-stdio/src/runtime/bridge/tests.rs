use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::Notify;

use super::*;

#[derive(Clone)]
struct RecordedCall {
    protocol_version: Option<String>,
}

struct FakeTransport {
    replies: Mutex<VecDeque<Result<HttpReply, TransportError>>>,
    calls: Arc<Mutex<Vec<RecordedCall>>>,
}

#[async_trait]
impl HttpPostTransport for FakeTransport {
    async fn post(
        &self,
        _url: &Url,
        _bearer: &BearerToken,
        protocol_version: Option<&str>,
        _body: String,
    ) -> Result<HttpReply, TransportError> {
        if let Ok(mut calls) = self.calls.lock() {
            calls.push(RecordedCall {
                protocol_version: protocol_version.map(ToOwned::to_owned),
            });
        }
        self.replies
            .lock()
            .ok()
            .and_then(|mut q| q.pop_front())
            .unwrap_or(Err(TransportError::Http("no mock reply".to_owned())))
    }
}

#[tokio::test]
async fn forwards_protocol_version_and_skips_202_notifications() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let transport = FakeTransport {
        replies: Mutex::new(VecDeque::from([
            Ok(HttpReply {
                status: 200,
                body: br#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-11-25"}}"#
                    .to_vec(),
            }),
            Ok(HttpReply {
                status: 202,
                body: Vec::new(),
            }),
            Ok(HttpReply {
                status: 200,
                body: b"{\n  \"jsonrpc\": \"2.0\",\n  \"id\": 2,\n  \"result\": {}\n}".to_vec(),
            }),
        ])),
        calls: Arc::clone(&calls),
    };

    let Ok(url) = Url::parse("http://127.0.0.1:7420/mcp") else {
        return;
    };
    let Ok(token) = BearerToken::new("tok-abc".to_owned()) else {
        return;
    };
    let mut bridge = Bridge::new(url, token, transport);

    let input = concat!(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-11-25\"}}\n",
        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n"
    );
    let mut reader = BufReader::new(input.as_bytes());
    let mut out = Vec::new();
    assert!(bridge.run(&mut reader, &mut out).await.is_ok());

    let out_str = String::from_utf8(out).unwrap_or_default();
    let lines: Vec<&str> = out_str.lines().collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(
        lines.first().copied(),
        Some(r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-11-25"}}"#)
    );
    assert_eq!(
        lines.get(1).copied(),
        Some(r#"{"jsonrpc":"2.0","id":2,"result":{}}"#)
    );

    let recorded = calls.lock().ok().map(|c| c.clone()).unwrap_or_default();
    assert_eq!(recorded.len(), 3);
    assert_eq!(
        recorded.first().and_then(|c| c.protocol_version.as_deref()),
        None
    );
    assert_eq!(
        recorded.get(1).and_then(|c| c.protocol_version.as_deref()),
        Some("2025-11-25")
    );
    assert_eq!(
        recorded.get(2).and_then(|c| c.protocol_version.as_deref()),
        Some("2025-11-25")
    );
}

#[tokio::test]
async fn wraps_401_and_transport_errors_for_requests_only() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let transport = FakeTransport {
        replies: Mutex::new(VecDeque::from([
            Ok(HttpReply {
                status: 401,
                body: br#"{"error":"unauthorized"}"#.to_vec(),
            }),
            Err(TransportError::Http("connection refused".to_owned())),
            Ok(HttpReply {
                status: 503,
                body: Vec::new(),
            }),
        ])),
        calls,
    };

    let Ok(url) = Url::parse("http://127.0.0.1:7420/mcp") else {
        return;
    };
    let Ok(token) = BearerToken::new("tok-abc".to_owned()) else {
        return;
    };
    let mut bridge = Bridge::new(url, token, transport);

    let input = concat!(
        "{\"jsonrpc\":\"2.0\",\"id\":10,\"method\":\"tools/list\"}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":11,\"method\":\"ping\"}\n",
        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/cancelled\"}\n"
    );
    let mut reader = BufReader::new(input.as_bytes());
    let mut out = Vec::new();
    assert!(bridge.run(&mut reader, &mut out).await.is_ok());

    let out_str = String::from_utf8(out).unwrap_or_default();
    let mut by_id: HashMap<i64, i64> = HashMap::new();
    for line in out_str.lines() {
        if let Ok(val) = serde_json::from_str::<Value>(line) {
            if let (Some(id), Some(code)) = (
                val.get("id").and_then(Value::as_i64),
                val.get("error")
                    .and_then(|e| e.get("code"))
                    .and_then(Value::as_i64),
            ) {
                by_id.insert(id, code);
            }
        }
    }
    assert_eq!(by_id.len(), 2);
    assert!(by_id.contains_key(&10));
    assert!(by_id.contains_key(&11));
    let mut codes: Vec<i64> = by_id.values().copied().collect();
    codes.sort_unstable();
    assert_eq!(codes, vec![JSONRPC_UNAUTHORIZED, JSONRPC_SERVER_ERROR]);
}

#[tokio::test]
async fn emits_parse_error_on_malformed_json_without_calling_hub() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let transport = FakeTransport {
        replies: Mutex::new(VecDeque::new()),
        calls: Arc::clone(&calls),
    };

    let Ok(url) = Url::parse("http://127.0.0.1:7420/mcp") else {
        return;
    };
    let Ok(token) = BearerToken::new("tok-abc".to_owned()) else {
        return;
    };
    let mut bridge = Bridge::new(url, token, transport);

    let mut reader = BufReader::new(b"{not-json\n".as_slice());
    let mut out = Vec::new();
    assert!(bridge.run(&mut reader, &mut out).await.is_ok());

    let recorded_len = calls.lock().ok().map(|c| c.len()).unwrap_or(1);
    assert_eq!(recorded_len, 0);

    let out_str = String::from_utf8(out).unwrap_or_default();
    let val: Option<Value> = serde_json::from_str(out_str.trim()).ok();
    assert_eq!(
        val.as_ref()
            .and_then(|v| v.get("error"))
            .and_then(|e| e.get("code")),
        Some(&Value::from(JSONRPC_PARSE_ERROR))
    );
}

#[tokio::test]
async fn empty_200_body_for_request_emits_server_error() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let transport = FakeTransport {
        replies: Mutex::new(VecDeque::from([Ok(HttpReply {
            status: 200,
            body: b"   ".to_vec(),
        })])),
        calls,
    };

    let Ok(url) = Url::parse("http://127.0.0.1:7420/mcp") else {
        return;
    };
    let Ok(token) = BearerToken::new("tok-abc".to_owned()) else {
        return;
    };
    let mut bridge = Bridge::new(url, token, transport);

    let mut reader = BufReader::new(br#"{"jsonrpc":"2.0","id":7,"method":"ping"}"#.as_slice());
    let mut out = Vec::new();
    assert!(bridge.run(&mut reader, &mut out).await.is_ok());

    let out_str = String::from_utf8(out).unwrap_or_default();
    let val: Option<Value> = serde_json::from_str(out_str.trim()).ok();
    assert_eq!(
        val.as_ref().and_then(|v| v.get("id")),
        Some(&Value::from(7))
    );
    assert_eq!(
        val.as_ref()
            .and_then(|v| v.get("error"))
            .and_then(|e| e.get("code")),
        Some(&Value::from(JSONRPC_SERVER_ERROR))
    );
}

#[tokio::test]
async fn concurrent_requests_do_not_head_of_line_block() {
    struct SlowFirstTransport {
        slow_started: Arc<Notify>,
        release_slow: Arc<Notify>,
    }

    #[async_trait]
    impl HttpPostTransport for SlowFirstTransport {
        async fn post(
            &self,
            _url: &Url,
            _bearer: &BearerToken,
            _protocol_version: Option<&str>,
            body: String,
        ) -> Result<HttpReply, TransportError> {
            let parsed: Value =
                serde_json::from_str(&body).map_err(|err| TransportError::Http(err.to_string()))?;
            let id = parsed.get("id").and_then(Value::as_i64).unwrap_or(0);
            if id == 1 {
                self.slow_started.notify_one();
                self.release_slow.notified().await;
                Ok(HttpReply {
                    status: 200,
                    body: br#"{"jsonrpc":"2.0","id":1,"result":{"tag":"slow"}}"#.to_vec(),
                })
            } else {
                Ok(HttpReply {
                    status: 200,
                    body: br#"{"jsonrpc":"2.0","id":2,"result":{"tag":"fast"}}"#.to_vec(),
                })
            }
        }
    }

    let slow_started = Arc::new(Notify::new());
    let release_slow = Arc::new(Notify::new());
    let transport = SlowFirstTransport {
        slow_started: Arc::clone(&slow_started),
        release_slow: Arc::clone(&release_slow),
    };
    let Ok(url) = Url::parse("http://127.0.0.1:7420/mcp") else {
        return;
    };
    let Ok(token) = BearerToken::new("tok-abc".to_owned()) else {
        return;
    };
    let mut bridge = Bridge::new(url, token, transport);

    let (mut stdin_tx, stdin_rx) = tokio::io::duplex(4096);
    let (stdout_tx, stdout_rx) = tokio::io::duplex(4096);

    let bridge_task = tokio::spawn(async move {
        let mut reader = BufReader::new(stdin_rx);
        let mut writer = stdout_tx;
        bridge.run(&mut reader, &mut writer).await
    });

    let mut stdout_reader = BufReader::new(stdout_rx);

    // Send slow request #1 and wait until it is actively blocked in transport.
    assert!(stdin_tx
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\"}\n")
        .await
        .is_ok());
    slow_started.notified().await;

    // Send fast request #2 while #1 is still blocked.
    assert!(stdin_tx
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n")
        .await
        .is_ok());

    // Fast request #2 MUST arrive on stdout BEFORE slow request #1 is released!
    let mut first_line = String::new();
    let read_fast = tokio::time::timeout(
        Duration::from_secs(2),
        stdout_reader.read_line(&mut first_line),
    )
    .await;
    assert!(read_fast.is_ok(), "fast request was head-of-line blocked");
    assert_eq!(
        first_line.trim(),
        r#"{"jsonrpc":"2.0","id":2,"result":{"tag":"fast"}}"#
    );

    // Now release slow request #1 and close stdin.
    release_slow.notify_one();
    drop(stdin_tx);

    let mut second_line = String::new();
    let read_slow = tokio::time::timeout(
        Duration::from_secs(2),
        stdout_reader.read_line(&mut second_line),
    )
    .await;
    assert!(read_slow.is_ok());
    assert_eq!(
        second_line.trim(),
        r#"{"jsonrpc":"2.0","id":1,"result":{"tag":"slow"}}"#
    );

    let join_res = tokio::time::timeout(Duration::from_secs(2), bridge_task).await;
    assert!(join_res.is_ok());
}

#[tokio::test]
async fn cancelled_notification_aborts_in_flight_request_and_notifies_hub() {
    struct CancelAwareTransport {
        req_started: Arc<Notify>,
        hub_saw_cancel: Arc<AtomicBool>,
    }

    #[async_trait]
    impl HttpPostTransport for CancelAwareTransport {
        async fn post(
            &self,
            _url: &Url,
            _bearer: &BearerToken,
            _protocol_version: Option<&str>,
            body: String,
        ) -> Result<HttpReply, TransportError> {
            let parsed: Value =
                serde_json::from_str(&body).map_err(|err| TransportError::Http(err.to_string()))?;
            if parsed.get("method").and_then(Value::as_str) == Some("notifications/cancelled") {
                self.hub_saw_cancel.store(true, Ordering::SeqCst);
                return Ok(HttpReply {
                    status: 202,
                    body: Vec::new(),
                });
            }
            self.req_started.notify_one();
            std::future::pending::<()>().await;
            Ok(HttpReply {
                status: 200,
                body: Vec::new(),
            })
        }
    }

    let req_started = Arc::new(Notify::new());
    let hub_saw_cancel = Arc::new(AtomicBool::new(false));
    let transport = CancelAwareTransport {
        req_started: Arc::clone(&req_started),
        hub_saw_cancel: Arc::clone(&hub_saw_cancel),
    };
    let Ok(url) = Url::parse("http://127.0.0.1:7420/mcp") else {
        return;
    };
    let Ok(token) = BearerToken::new("tok-abc".to_owned()) else {
        return;
    };
    let mut bridge = Bridge::new(url, token, transport);

    let (mut stdin_tx, stdin_rx) = tokio::io::duplex(4096);
    let bridge_task = tokio::spawn(async move {
        let mut reader = BufReader::new(stdin_rx);
        let mut out = Vec::new();
        let res = bridge.run(&mut reader, &mut out).await;
        (res, out)
    });

    assert!(stdin_tx
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":99,\"method\":\"tools/call\"}\n")
        .await
        .is_ok());
    req_started.notified().await;

    assert!(stdin_tx
        .write_all(
            b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/cancelled\",\"params\":{\"requestId\":99}}\n"
        )
        .await
        .is_ok());
    drop(stdin_tx);

    let done = tokio::time::timeout(Duration::from_secs(2), bridge_task).await;
    assert!(
        done.is_ok(),
        "bridge must abort cancelled in-flight task promptly"
    );
    if let Ok(Ok((res, out))) = done {
        assert!(res.is_ok());
        assert!(
            out.is_empty(),
            "aborted request must not emit stale output on stdout"
        );
    }
    assert!(hub_saw_cancel.load(Ordering::SeqCst));
}

#[tokio::test]
async fn extracts_jsonrpc_messages_from_sse_stream_responses() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let transport = FakeTransport {
        replies: Mutex::new(VecDeque::from([Ok(HttpReply {
            status: 200,
            body:
                b"event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":9,\"result\":{\"ok\":true}}\n\n"
                    .to_vec(),
        })])),
        calls,
    };

    let Ok(url) = Url::parse("http://127.0.0.1:7420/mcp") else {
        return;
    };
    let Ok(token) = BearerToken::new("tok-abc".to_owned()) else {
        return;
    };
    let mut bridge = Bridge::new(url, token, transport);

    let mut reader = BufReader::new(br#"{"jsonrpc":"2.0","id":9,"method":"ping"}"#.as_slice());
    let mut out = Vec::new();
    assert!(bridge.run(&mut reader, &mut out).await.is_ok());

    let out_str = String::from_utf8(out).unwrap_or_default();
    assert_eq!(
        out_str.trim(),
        r#"{"jsonrpc":"2.0","id":9,"result":{"ok":true}}"#
    );
}

#[tokio::test]
async fn exits_promptly_when_stdout_is_closed_during_initialize() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let transport = FakeTransport {
        replies: Mutex::new(VecDeque::from([Ok(HttpReply {
            status: 200,
            body: br#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-11-25"}}"#.to_vec(),
        })])),
        calls,
    };

    let Ok(url) = Url::parse("http://127.0.0.1:7420/mcp") else {
        return;
    };
    let Ok(token) = BearerToken::new("tok-abc".to_owned()) else {
        return;
    };
    let mut bridge = Bridge::new(url, token, transport);

    let (mut stdin_tx, stdin_rx) = tokio::io::duplex(4096);
    let (mut stdout_tx, stdout_rx) = tokio::io::duplex(64);
    drop(stdout_rx);

    assert!(stdin_tx
        .write_all(
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-11-25\"}}\n"
        )
        .await
        .is_ok());

    let res = tokio::time::timeout(Duration::from_secs(2), async {
        let mut reader = BufReader::new(stdin_rx);
        bridge.run(&mut reader, &mut stdout_tx).await
    })
    .await;
    drop(stdin_tx);

    assert!(
        res.is_ok(),
        "bridge must exit promptly when stdout is closed during initialize"
    );
    if let Ok(run_res) = res {
        assert!(run_res.is_err());
    }
}
