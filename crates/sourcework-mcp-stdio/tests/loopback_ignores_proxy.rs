#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::sync::mpsc;

#[test]
fn loopback_hub_requests_ignore_http_proxy() {
    let closed_port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let unreachable_proxy = format!("http://127.0.0.1:{closed_port}");

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let hub_addr = listener.local_addr().unwrap();
    let (tx, rx) = mpsc::channel();

    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0u8; 4096];
        let n = stream.read(&mut buf).unwrap();
        let request = String::from_utf8_lossy(buf.get(..n).unwrap_or_default()).into_owned();
        let _ = tx.send(request);
        let body = r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18"}}"#;
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        stream.write_all(response.as_bytes()).unwrap();
        stream.flush().unwrap();
    });

    let mut child = Command::new(env!("CARGO_BIN_EXE_sourcework-mcp-stdio"))
        .arg("--hub")
        .arg(format!("http://{hub_addr}/mcp"))
        .env("SOURCEWORK_HUB_TOKEN", "loopback-test-token")
        .env("HTTP_PROXY", &unreachable_proxy)
        .env("http_proxy", &unreachable_proxy)
        .env("HTTPS_PROXY", &unreachable_proxy)
        .env("https_proxy", &unreachable_proxy)
        .env("ALL_PROXY", &unreachable_proxy)
        .env("all_proxy", &unreachable_proxy)
        .env_remove("NO_PROXY")
        .env_remove("no_proxy")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn sourcework-mcp-stdio");

    {
        let mut stdin = child.stdin.take().unwrap();
        stdin
            .write_all(
                br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}
"#,
            )
            .unwrap();
    }

    let output = child.wait_with_output().unwrap();
    server.join().unwrap();

    assert!(
        output.status.success(),
        "bridge failed; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        stdout.trim(),
        r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18"}}"#
    );

    let received = rx.recv().unwrap();
    assert!(
        received
            .to_ascii_lowercase()
            .contains("authorization: bearer loopback-test-token"),
        "expected bearer header on direct loopback request, got: {received}"
    );
}
