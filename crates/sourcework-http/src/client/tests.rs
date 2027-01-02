use std::error::Error;
use std::time::Duration;

use bytes::Bytes;
use http::{Response, StatusCode};

use super::{
    loopback_client_builder, reqwest_client_builder, shared_client, shared_loopback_client,
    shared_tls_config, trusted_roots,
};

const FRAMES: usize = 2_000;
const FRAME: &[u8] = b"data: {}\n\n";

async fn serve_event_stream(listener: tokio::net::TcpListener) {
    let (socket, _) = listener.accept().await.unwrap();
    let mut connection = h2::server::handshake(socket).await.unwrap();
    while let Some(Ok((_request, mut respond))) = connection.accept().await {
        tokio::spawn(async move {
            let response = Response::builder()
                .status(StatusCode::OK)
                .header("content-type", "text/event-stream")
                .body(())
                .unwrap();
            let mut stream = respond.send_response(response, false).unwrap();
            for _ in 0..FRAMES {
                stream.send_data(Bytes::from_static(FRAME), false).unwrap();
            }
            stream.send_data(Bytes::new(), true).unwrap();
        });
    }
}

fn error_chain(error: &dyn Error) -> String {
    let mut parts = vec![error.to_string()];
    let mut source = error.source();
    while let Some(next) = source {
        parts.push(next.to_string());
        source = next.source();
    }
    parts.join(": ")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reader_that_falls_behind_keeps_the_connection() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(serve_event_stream(listener));

    let client = loopback_client_builder()
        .http2_prior_knowledge()
        .build()
        .unwrap();

    let read = async {
        let mut response = client
            .get(format!("http://127.0.0.1:{port}/"))
            .send()
            .await
            .map_err(|error| error_chain(&error))?;
        tokio::time::sleep(Duration::from_millis(500)).await;
        let mut total = 0;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| error_chain(&error))?
        {
            total += chunk.len();
        }
        Ok::<usize, String>(total)
    };

    let total = tokio::time::timeout(Duration::from_secs(30), read)
        .await
        .expect("the read timed out")
        .unwrap_or_else(|chain| panic!("the body failed to read: {chain}"));
    assert_eq!(total, FRAMES * FRAME.len());
}

#[test]
fn every_client_shares_one_reading_of_the_trusted_certificates() {
    let first = trusted_roots().expect("this machine trusts no certificate");
    let tls_first = shared_tls_config().expect("prebuilt rustls ClientConfig should exist");
    reqwest_client_builder()
        .build()
        .expect("a client takes the prebuilt rustls ClientConfig");
    let later = trusted_roots().expect("this machine trusts no certificate");
    let tls_later = shared_tls_config().expect("prebuilt rustls ClientConfig should exist");
    assert!(std::ptr::eq(first, later));
    assert!(std::sync::Arc::ptr_eq(&tls_first, &tls_later));
    assert_eq!(
        tls_first.alpn_protocols,
        vec![b"h2".to_vec(), b"http/1.1".to_vec()]
    );
}

#[test]
fn shared_clients_and_custom_builders_build_cleanly() {
    let _public_a = shared_client().expect("shared public client builds");
    let _public_b = shared_client().expect("shared public client clones");
    let _loop_a = shared_loopback_client().expect("shared loopback client builds");
    let _loop_b = shared_loopback_client().expect("shared loopback client clones");

    // Custom builders (cookie jars, redirect overrides, timeouts) still work
    // cleanly on top of the prebuilt TLS configuration.
    reqwest_client_builder()
        .cookie_store(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .build()
        .expect("custom builder with cookie jar builds cleanly");
}

#[tokio::test]
async fn a_dropped_connection_shows_why_the_request_failed() {
    use sourcework_core::shared::error::WithCauses;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut seen = Vec::new();
        let mut buffer = [0u8; 256];
        while !seen.windows(4).any(|window| window == b"\r\n\r\n") {
            match stream.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(count) => seen.extend_from_slice(&buffer[..count]),
            }
        }
        let _ = stream.shutdown().await;
    });

    let result = reqwest::Client::new()
        .get(format!("http://{addr}/"))
        .send()
        .await;
    if server.is_finished() {
        server.await.unwrap();
    } else {
        server.abort();
    }

    let Err(error) = result else {
        panic!("the dropped connection must fail the request");
    };
    let shown = WithCauses(&error).to_string();
    let top = error.to_string();
    assert!(shown.starts_with(&top), "{shown}");
    assert!(shown.len() > top.len(), "{shown}");
}
