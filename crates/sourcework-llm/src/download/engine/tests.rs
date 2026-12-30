//! Tests for the HTTP download engine.
use super::*;
use sha2::{Digest, Sha256};

#[test]
fn nested_mount_is_more_specific_than_root_mount() {
    assert!(
        mount_point_specificity(Path::new("/Volumes/External"))
            > mount_point_specificity(Path::new("/"))
    );
}

#[cfg(windows)]
#[test]
fn a_canonicalized_windows_path_is_owned_by_its_drive() {
    assert_eq!(
        owning_mount(
            Path::new(r"\\?\C:\Users\me\.cache\sourcework\models\m"),
            [Path::new(r"C:\"), Path::new(r"D:\")]
        ),
        Some(Path::new(r"C:\"))
    );
}

#[cfg(windows)]
#[test]
fn a_verbatim_unc_path_is_not_put_on_a_drive() {
    assert_eq!(
        owning_mount(Path::new(r"\\?\UNC\server\share\m"), [Path::new(r"C:\")]),
        None
    );
}

#[test]
fn the_most_specific_mount_owns_the_path() {
    #[cfg(not(windows))]
    let (path, root, nested) = ("/Volumes/External/models/m", "/", "/Volumes/External");
    #[cfg(windows)]
    let (path, root, nested) = (r"C:\mnt\ext\models\m", r"C:\", r"C:\mnt\ext");
    assert_eq!(
        owning_mount(Path::new(path), [Path::new(root), Path::new(nested)]),
        Some(Path::new(nested))
    );
}

#[test]
fn redirect_location_is_resolved_against_request_url() {
    assert_eq!(
        resolve_redirect_location(
            "https://huggingface.co/org/model/resolve/main/model.gguf",
            "../../blobs/abc"
        )
        .expect("resolve relative redirect"),
        "https://huggingface.co/org/model/blobs/abc"
    );
}

fn temp_path(file_name: &str) -> PathBuf {
    std::env::temp_dir().join(file_name)
}

/// Collect progress events from the mpsc channel.
///
/// Collects (bytes_downloaded, speed) tuples until timeout or channel closes
async fn collect_progress_events(
    mut rx: tokio::sync::mpsc::UnboundedReceiver<(u64, f64)>,
    timeout: Duration,
) -> Vec<(u64, f64)> {
    let mut events = Vec::new();
    let deadline = tokio::time::Instant::now() + timeout;

    while tokio::time::Instant::now() < deadline {
        match tokio::time::timeout(Duration::from_millis(50), rx.recv()).await {
            Ok(Some(event)) => events.push(event),
            Ok(None) => break, // Channel closed
            Err(_) => break,   // Timeout
        }
    }

    events
}

#[tokio::test]
async fn complete_local_file_is_not_requested_again() {
    let destination = temp_path("engine_already_complete.bin");
    let payload = b"already on disk";
    tokio::fs::write(&destination, payload)
        .await
        .expect("write fixture");
    let total = payload.len() as u64;

    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let callback: ProgressCallback = Arc::new(move |bytes, speed| {
        let _ = tx.send((bytes, speed));
    });

    // Port 9 is the discard service: if the engine issued a request here
    // the test would fail with a connection error instead of completing.
    let result = HttpDownloadEngine::new_for_local_test()
        .expect("engine")
        .download_impl(
            "http://127.0.0.1:9/never-requested.bin",
            &destination,
            Some(total),
            Some(callback),
            None,
            Some(total),
        )
        .await
        .expect("complete file short-circuits the transfer");

    assert_eq!(result.bytes_downloaded, total);
    assert_eq!(result.total_bytes, Some(total));
    assert_eq!(
        result.sha256_checksum,
        format!("{:x}", Sha256::digest(payload))
    );

    let events = collect_progress_events(rx, Duration::from_millis(200)).await;
    assert_eq!(events, vec![(total, 0.0)]);

    let _ = tokio::fs::remove_file(&destination).await;
}

#[tokio::test]
async fn complete_local_file_with_wrong_length_is_rejected() {
    let destination = temp_path("engine_wrong_length.bin");
    tokio::fs::write(&destination, b"short")
        .await
        .expect("write fixture");

    let result = HttpDownloadEngine::new_for_local_test()
        .expect("engine")
        .complete_from_local_file("http://127.0.0.1:9/x.bin", &destination, 1_000, None)
        .await;

    assert!(matches!(result, Err(DownloadError::ValidationFailed(_))));
    let _ = tokio::fs::remove_file(&destination).await;
}

#[test]
fn test_is_content_length_valid_none() {
    assert!(!is_content_length_valid(None));
}

#[test]
fn test_is_content_length_valid_zero() {
    assert!(!is_content_length_valid(Some(0)));
}

#[test]
fn test_is_content_length_valid_small_redirect_html() {
    assert!(!is_content_length_valid(Some(1309)));
}

#[test]
fn test_is_content_length_valid_just_below_threshold() {
    assert!(!is_content_length_valid(Some(MIN_VALID_MODEL_SIZE - 1)));
}

#[test]
fn test_is_content_length_valid_at_threshold() {
    assert!(is_content_length_valid(Some(MIN_VALID_MODEL_SIZE)));
}

#[test]
fn test_is_content_length_valid_above_threshold() {
    assert!(is_content_length_valid(Some(MIN_VALID_MODEL_SIZE + 1)));
}

#[test]
fn test_is_content_length_valid_typical_model_file() {
    assert!(is_content_length_valid(Some(724_923)));
}

#[test]
fn test_is_content_length_valid_large_file() {
    assert!(is_content_length_valid(Some(1024 * 1024 * 1024)));
}

#[test]
fn test_resolved_resume_offset_requires_partial_content_and_matching_content_range() {
    assert_eq!(
        HttpDownloadEngine::resolved_resume_offset(
            Some(1024),
            StatusCode::PARTIAL_CONTENT,
            Some(1024),
        )
        .unwrap(),
        1024
    );
    assert!(matches!(
        HttpDownloadEngine::resolved_resume_offset(
            Some(1024),
            StatusCode::PARTIAL_CONTENT,
            Some(0),
        ),
        Err(DownloadError::InvalidResponse(_))
    ));
    assert!(matches!(
        HttpDownloadEngine::resolved_resume_offset(Some(1024), StatusCode::PARTIAL_CONTENT, None),
        Err(DownloadError::InvalidResponse(_))
    ));
    assert_eq!(
        HttpDownloadEngine::resolved_resume_offset(Some(1024), StatusCode::OK, None).unwrap(),
        0
    );
    assert_eq!(
        HttpDownloadEngine::resolved_resume_offset(None, StatusCode::OK, None).unwrap(),
        0
    );
}

#[test]
fn test_is_retryable_error_covers_transient_http() {
    assert!(HttpDownloadEngine::is_retryable_error(
        &DownloadError::NetworkError("connection reset".to_string())
    ));
    assert!(HttpDownloadEngine::is_retryable_error(
        &DownloadError::HttpError {
            status: 503,
            message: "service unavailable".to_string()
        }
    ));
    assert!(!HttpDownloadEngine::is_retryable_error(
        &DownloadError::HttpError {
            status: 404,
            message: "not found".to_string()
        }
    ));
}

#[tokio::test]
async fn a_complete_part_is_hashed_with_no_request_when_the_total_is_known() {
    let dir = tempfile::tempdir().unwrap();
    let destination = dir.path().join("x.bin.part");
    std::fs::write(&destination, vec![1u8; 100]).unwrap();
    let engine = HttpDownloadEngine::new_for_local_test().unwrap();

    // Nothing listens on this port: any request would fail.
    let result = engine
        .download(DownloadOptions {
            url: "http://127.0.0.1:9/x.bin".into(),
            destination,
            resume_from: Some(100),
            progress_callback: None,
            auth_token: None,
            known_total: Some(100),
        })
        .await
        .unwrap();

    assert_eq!(result.bytes_downloaded, 100);
}

#[tokio::test]
async fn get_file_size_sends_bearer_token_on_head_and_range_probe() {
    use wiremock::{
        matchers::{header, method, path},
        Mock, MockServer, ResponseTemplate,
    };

    let server = MockServer::start().await;
    // Unauthenticated HEAD fails with 401; authenticated HEAD returns 200 without Content-Length
    // so get_file_size falls back to GET Range: bytes=0-0, which also requires the token.
    Mock::given(method("HEAD"))
        .and(path("/gated.gguf"))
        .and(header("authorization", "Bearer hf_secret"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("HEAD"))
        .and(path("/gated.gguf"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/gated.gguf"))
        .and(header("range", "bytes=0-0"))
        .and(header("authorization", "Bearer hf_secret"))
        .respond_with(ResponseTemplate::new(206).insert_header("content-range", "bytes 0-0/20480"))
        .expect(1)
        .mount(&server)
        .await;

    let engine = HttpDownloadEngine::new_for_local_test().unwrap();
    let url = format!("{}/gated.gguf", server.uri());
    let (size, final_url) = engine
        .get_file_size(&url, Some("hf_secret"))
        .await
        .expect("authenticated probe should succeed");
    assert_eq!(size, Some(20480));
    assert_eq!(final_url, url);
}

#[tokio::test]
async fn get_file_size_sends_bearer_token_on_redirect_with_linked_size() {
    use wiremock::{
        matchers::{header, method, path},
        Mock, MockServer, ResponseTemplate,
    };

    let server = MockServer::start().await;
    Mock::given(method("HEAD"))
        .and(path("/resolve/main/model.gguf"))
        .and(header("authorization", "Bearer hf_redirect_token"))
        .respond_with(
            ResponseTemplate::new(302)
                .insert_header("location", "/cdn/model.gguf")
                .insert_header("x-linked-size", "40960"),
        )
        .expect(1)
        .mount(&server)
        .await;

    let engine = HttpDownloadEngine::new_for_local_test().unwrap();
    let url = format!("{}/resolve/main/model.gguf", server.uri());
    let (size, final_url) = engine
        .get_file_size(&url, Some("hf_redirect_token"))
        .await
        .expect("authenticated redirect probe should succeed");
    assert_eq!(size, Some(40960));
    assert_eq!(final_url, format!("{}/cdn/model.gguf", server.uri()));
}

#[tokio::test]
async fn get_file_size_strips_auth_on_untrusted_redirect_without_linked_size() {
    use wiremock::{
        matchers::{header, header_exists, method, path},
        Mock, MockServer, ResponseTemplate,
    };

    let source = MockServer::start().await;
    let untrusted = MockServer::start().await;

    Mock::given(method("HEAD"))
        .and(path("/resolve/main/model.gguf"))
        .and(header("authorization", "Bearer hf_secret"))
        .respond_with(
            ResponseTemplate::new(307)
                .insert_header("location", format!("{}/blob.gguf", untrusted.uri())),
        )
        .expect(1)
        .mount(&source)
        .await;

    // Untrusted target refuses requests that carry an Authorization header on both HEAD and GET Range probes.
    Mock::given(method("HEAD"))
        .and(path("/blob.gguf"))
        .and(header_exists("authorization"))
        .respond_with(ResponseTemplate::new(400))
        .expect(0)
        .mount(&untrusted)
        .await;
    Mock::given(method("HEAD"))
        .and(path("/blob.gguf"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&untrusted)
        .await;
    Mock::given(method("GET"))
        .and(path("/blob.gguf"))
        .and(header_exists("authorization"))
        .respond_with(ResponseTemplate::new(400))
        .expect(0)
        .mount(&untrusted)
        .await;
    Mock::given(method("GET"))
        .and(path("/blob.gguf"))
        .and(header("range", "bytes=0-0"))
        .respond_with(ResponseTemplate::new(206).insert_header("content-range", "bytes 0-0/32768"))
        .expect(1)
        .mount(&untrusted)
        .await;

    let engine = HttpDownloadEngine::new_for_local_test().unwrap();
    let (size, final_url) = engine
        .get_file_size(
            &format!("{}/resolve/main/model.gguf", source.uri()),
            Some("hf_secret"),
        )
        .await
        .expect("redirect to untrusted host should succeed without leaking auth header");
    assert_eq!(size, Some(32768));
    assert_eq!(final_url, format!("{}/blob.gguf", untrusted.uri()));
}

#[tokio::test]
async fn retry_sends_if_range_etag_and_restarts_clean_when_upstream_changes() {
    use wiremock::{
        matchers::{header, method, path},
        Mock, MockServer, ResponseTemplate,
    };

    let server = MockServer::start().await;
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("model.gguf.part");
    let url = format!("{}/model.gguf", server.uri());

    // First attempt returns 200 with ETag "v1" and a truncated body (60 bytes vs expected 100),
    // triggering a retryable premature-stream-end error after writing the partial bytes.
    Mock::given(method("GET"))
        .and(path("/model.gguf"))
        .and(wiremock::matchers::header_exists("range"))
        .and(header("if-range", "\"v1\""))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("etag", "\"v2\"")
                .set_body_bytes(vec![0xBBu8; 100]),
        )
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/model.gguf"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("etag", "\"v1\"")
                .set_body_bytes(vec![0xAAu8; 60]),
        )
        .expect(1)
        .mount(&server)
        .await;

    let engine = HttpDownloadEngine::new_for_local_test().unwrap();
    let result = engine
        .download_with_retry(&url, &part, None, None, None, Some(100))
        .await
        .expect("If-Range mismatch 200 OK should restart clean");

    assert_eq!(result.bytes_downloaded, 100);
    assert_eq!(std::fs::read(&part).unwrap(), vec![0xBBu8; 100]);
}

#[tokio::test]
async fn get_file_size_does_not_treat_206_content_length_1_as_total_size() {
    use wiremock::{
        matchers::{header, method, path},
        Mock, MockServer, ResponseTemplate,
    };

    let server = MockServer::start().await;
    Mock::given(method("HEAD"))
        .and(path("/unknown-total.gguf"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/unknown-total.gguf"))
        .and(header("range", "bytes=0-0"))
        .respond_with(
            ResponseTemplate::new(206)
                .insert_header("content-range", "bytes 0-0/*")
                .set_body_bytes(vec![0u8; 1]),
        )
        .expect(1)
        .mount(&server)
        .await;

    let engine = HttpDownloadEngine::new_for_local_test().unwrap();
    let url = format!("{}/unknown-total.gguf", server.uri());
    let (size, _) = engine.get_file_size(&url, None).await.unwrap();
    assert_eq!(
        size, None,
        "206 Partial Content Content-Length: 1 must not be treated as total file size"
    );

    // 200 OK fallback (server ignored Range) still reads Content-Length as total size.
    Mock::given(method("HEAD"))
        .and(path("/full-200.gguf"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/full-200.gguf"))
        .and(header("range", "bytes=0-0"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![0u8; 20_480]))
        .expect(1)
        .mount(&server)
        .await;
    let (size, _) = engine
        .get_file_size(&format!("{}/full-200.gguf", server.uri()), None)
        .await
        .unwrap();
    assert_eq!(size, Some(20_480));
}

#[tokio::test]
async fn resume_206_verifies_content_range_start_and_rejects_mismatch() {
    use wiremock::{
        matchers::{header, method, path},
        Mock, MockServer, ResponseTemplate,
    };

    let server = MockServer::start().await;
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("resume.gguf.part");
    std::fs::write(&part, vec![0xAAu8; 50]).unwrap();

    // Mismatched Content-Range start (0 instead of 50) must be rejected without corrupting .part.
    Mock::given(method("GET"))
        .and(path("/mismatch.gguf"))
        .and(header("range", "bytes=50-"))
        .respond_with(
            ResponseTemplate::new(206)
                .insert_header("content-range", "bytes 0-99/100")
                .set_body_bytes(vec![0xBBu8; 100]),
        )
        .expect(1)
        .mount(&server)
        .await;

    let engine = HttpDownloadEngine::new_for_local_test().unwrap();
    let err = engine
        .download_impl(
            &format!("{}/mismatch.gguf", server.uri()),
            &part,
            Some(50),
            None,
            None,
            Some(100),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DownloadError::InvalidResponse(_)), "{err:?}");
    assert_eq!(std::fs::read(&part).unwrap(), vec![0xAAu8; 50]);

    // Matching Content-Range start appends cleanly and hashes the full file.
    Mock::given(method("GET"))
        .and(path("/match.gguf"))
        .and(header("range", "bytes=50-"))
        .respond_with(
            ResponseTemplate::new(206)
                .insert_header("content-range", "bytes 50-99/100")
                .set_body_bytes(vec![0xBBu8; 50]),
        )
        .expect(1)
        .mount(&server)
        .await;

    let result = engine
        .download_impl(
            &format!("{}/match.gguf", server.uri()),
            &part,
            Some(50),
            None,
            None,
            Some(100),
        )
        .await
        .unwrap();
    assert_eq!(result.bytes_downloaded, 100);
    let mut expected = vec![0xAAu8; 50];
    expected.extend(vec![0xBBu8; 50]);
    assert_eq!(std::fs::read(&part).unwrap(), expected);
}

#[tokio::test]
async fn http_416_restarts_from_byte_0_once() {
    use wiremock::{
        matchers::{header, method, path},
        Mock, MockServer, ResponseTemplate,
    };

    let server = MockServer::start().await;
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("shrunk.gguf.part");
    std::fs::write(&part, vec![0xAAu8; 150]).unwrap();

    // First attempt with stale Range: bytes=150- gets 416; retry without Range gets 200.
    Mock::given(method("GET"))
        .and(path("/shrunk.gguf"))
        .and(header("range", "bytes=150-"))
        .respond_with(ResponseTemplate::new(416).insert_header("content-range", "bytes */100"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/shrunk.gguf"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![0xCCu8; 100]))
        .expect(1)
        .mount(&server)
        .await;

    let engine = HttpDownloadEngine::new_for_local_test().unwrap();
    let result = engine
        .download_with_retry(
            &format!("{}/shrunk.gguf", server.uri()),
            &part,
            Some(150),
            None,
            None,
            None,
        )
        .await
        .expect("416 should delete .part and restart from byte 0");
    assert_eq!(result.bytes_downloaded, 100);
    assert_eq!(std::fs::read(&part).unwrap(), vec![0xCCu8; 100]);
}

/// The file was replaced by a smaller one after its size was read: neither the
/// old size nor the old bytes may fail the restarted download.
#[tokio::test]
async fn a_416_restart_takes_the_size_the_server_now_gives() {
    use wiremock::{
        matchers::{header, method, path},
        Mock, MockServer, ResponseTemplate,
    };

    let server = MockServer::start().await;
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("replaced.gguf.part");
    std::fs::write(&part, vec![0xAAu8; 150]).unwrap();
    Mock::given(method("GET"))
        .and(path("/replaced.gguf"))
        .and(header("range", "bytes=150-"))
        .respond_with(ResponseTemplate::new(416).insert_header("content-range", "bytes */100"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/replaced.gguf"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![0xCCu8; 100]))
        .expect(1)
        .mount(&server)
        .await;

    let result = HttpDownloadEngine::new_for_local_test()
        .unwrap()
        .download_with_retry(
            &format!("{}/replaced.gguf", server.uri()),
            &part,
            Some(150),
            None,
            None,
            Some(200),
        )
        .await
        .expect("the server's own size replaces the one read earlier");
    assert_eq!(result.bytes_downloaded, 100);
    assert_eq!(std::fs::read(&part).unwrap(), vec![0xCCu8; 100]);
}

#[tokio::test]
async fn a_changed_file_of_another_size_is_downloaded_whole() {
    use wiremock::{
        matchers::{header, method, path},
        Mock, MockServer, ResponseTemplate,
    };

    let server = MockServer::start().await;
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("grown.gguf.part");
    Mock::given(method("GET"))
        .and(path("/grown.gguf"))
        .and(header("if-range", "\"v1\""))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("etag", "\"v2\"")
                .set_body_bytes(vec![0xBBu8; 140]),
        )
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/grown.gguf"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("etag", "\"v1\"")
                .set_body_bytes(vec![0xAAu8; 60]),
        )
        .expect(1)
        .mount(&server)
        .await;

    let result = HttpDownloadEngine::new_for_local_test()
        .unwrap()
        .download_with_retry(
            &format!("{}/grown.gguf", server.uri()),
            &part,
            None,
            None,
            None,
            Some(100),
        )
        .await
        .expect("the new file's size replaces the old one's");
    assert_eq!(result.bytes_downloaded, 140);
    assert_eq!(std::fs::read(&part).unwrap(), vec![0xBBu8; 140]);
}

#[tokio::test]
async fn stale_presigned_redirect_403_re_resolves_source_url_without_leaking_bearer() {
    use wiremock::{
        matchers::{header, header_exists, method, path, query_param},
        Mock, MockServer, ResponseTemplate,
    };

    let hub = MockServer::start().await;
    let cdn = MockServer::start().await;
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("presigned.gguf.part");

    // Hub redirects first HEAD to expired presigned URL, second HEAD to fresh presigned URL.
    Mock::given(method("HEAD"))
        .and(path("/org/repo/resolve/main/model.gguf"))
        .and(header("authorization", "Bearer hf_secret"))
        .respond_with(
            ResponseTemplate::new(302)
                .insert_header(
                    "location",
                    format!("{}/blob?X-Amz-Signature=expired", cdn.uri()),
                )
                .insert_header("x-linked-size", "100"),
        )
        .up_to_n_times(1)
        .expect(1)
        .mount(&hub)
        .await;
    Mock::given(method("HEAD"))
        .and(path("/org/repo/resolve/main/model.gguf"))
        .and(header("authorization", "Bearer hf_secret"))
        .respond_with(
            ResponseTemplate::new(302)
                .insert_header(
                    "location",
                    format!("{}/blob?X-Amz-Signature=fresh", cdn.uri()),
                )
                .insert_header("x-linked-size", "100"),
        )
        .expect(1)
        .mount(&hub)
        .await;

    // CDN refuses any Bearer token on presigned URLs.
    Mock::given(method("GET"))
        .and(path("/blob"))
        .and(header_exists("authorization"))
        .respond_with(ResponseTemplate::new(400))
        .expect(0)
        .mount(&cdn)
        .await;
    Mock::given(method("GET"))
        .and(path("/blob"))
        .and(query_param("X-Amz-Signature", "expired"))
        .respond_with(ResponseTemplate::new(403))
        .expect(1)
        .mount(&cdn)
        .await;
    Mock::given(method("GET"))
        .and(path("/blob"))
        .and(query_param("X-Amz-Signature", "fresh"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![0xDDu8; 100]))
        .expect(1)
        .mount(&cdn)
        .await;

    let engine = HttpDownloadEngine::new_for_local_test().unwrap();
    let result = engine
        .download(DownloadOptions {
            url: format!("{}/org/repo/resolve/main/model.gguf", hub.uri()),
            destination: part.clone(),
            resume_from: None,
            progress_callback: None,
            auth_token: Some("hf_secret".into()),
            known_total: None,
        })
        .await
        .expect("expired presigned redirect 403 should re-resolve from source URL");
    assert_eq!(result.bytes_downloaded, 100);
    assert_eq!(std::fs::read(&part).unwrap(), vec![0xDDu8; 100]);
}
