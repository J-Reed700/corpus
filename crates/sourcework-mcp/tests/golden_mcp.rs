//! Golden HTTP/JSON-RPC tests for `sourcework-mcp` using `tower::ServiceExt::oneshot`.

#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]
#![allow(clippy::panic)]
#![allow(clippy::indexing_slicing)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sourcework_hub::domain::{
    AuditEntry, Capability, CapabilitySet, ClientId, Cursor, Degradation, DocumentRef, FactKind,
    FactScope, Grant, GrantableSensitivity, HubError, HubResult, InstanceId, ListPage, Locator,
    MemoryFact, MemoryId, Passage, PassageId, PassageQuery, Provenance, RecallQuery, SearchPage,
    SourceRef, SourceText, TokenDigest, Trust, Validity, VaultId, VaultSelector,
};
use sourcework_hub::policy::EffectiveScope;
use sourcework_hub::ports::{AuditLog, GrantStore, MemoryRecall, PassageSearch, SourceReader};
use sourcework_hub::{Hub, ReadPorts};
use sourcework_mcp::{
    generate_bearer_token, router, BearerTokens, OriginHostPolicy, MCP_PROTOCOL_VERSION_HEADER,
    REQUEST_CANCELLED, RESOURCE_NOT_FOUND,
};
use tower::ServiceExt;

#[derive(Default)]
struct FakeSearch {
    degraded: bool,
}

#[async_trait]
impl PassageSearch for FakeSearch {
    async fn search(
        &self,
        q: &PassageQuery,
        _scope: &EffectiveScope,
    ) -> HubResult<SearchPage<Passage>> {
        let passage = Passage {
            id: PassageId::new("passage-1").unwrap(),
            document: DocumentRef {
                id: "doc-1".to_owned(),
                title: "Notes on Memory".to_owned(),
                path_or_url: Some("/notes/memory.md".to_owned()),
            },
            locator: Locator {
                page: Some(2),
                section: Some("Architecture".to_owned()),
                char_start: Some(10),
                char_end: Some(42),
            },
            text: format!("Match for: {}", q.query),
            score: 0.912,
            vaults: vec![VaultId::new("work").unwrap()],
            provenance: sample_provenance(),
        };
        if self.degraded {
            Ok(SearchPage::degraded(
                vec![passage],
                Degradation::EmbeddingsUnavailable,
            ))
        } else {
            Ok(SearchPage::ok(vec![passage]))
        }
    }
}

struct FakeReader;

#[async_trait]
impl SourceReader for FakeReader {
    async fn read(
        &self,
        at: &SourceRef,
        _cursor: Option<&Cursor>,
        _scope: &EffectiveScope,
    ) -> HubResult<ListPage<SourceText>> {
        match at {
            SourceRef::Passage(pid) if pid.as_str() == "passage-1" => Ok(ListPage::new(
                vec![SourceText {
                    id: pid.clone(),
                    document: DocumentRef {
                        id: "doc-1".to_owned(),
                        title: "Notes on Memory".to_owned(),
                        path_or_url: None,
                    },
                    locator: Locator {
                        page: Some(2),
                        ..Locator::default()
                    },
                    text: "Full passage body.".to_owned(),
                    vaults: vec![VaultId::new("work").unwrap()],
                    provenance: sample_provenance(),
                }],
                None,
            )),
            _ => Err(HubError::NotFound),
        }
    }
}

struct FakeRecall;

#[async_trait]
impl MemoryRecall for FakeRecall {
    async fn recall(
        &self,
        q: &RecallQuery,
        _scope: &EffectiveScope,
    ) -> HubResult<ListPage<MemoryFact>> {
        if q.cursor.as_ref().map(Cursor::as_str) == Some("bad-cursor") {
            return Err(HubError::InvalidCursor);
        }
        Ok(ListPage::new(
            vec![MemoryFact {
                id: MemoryId::new("mem-1").unwrap(),
                statement: "Prefers Rust over Go for core services.".to_owned(),
                kind: FactKind::Preference,
                scope: FactScope::Personal,
                validity: Validity::default(),
                evidence: Vec::new(),
                provenance: sample_provenance(),
            }],
            Some(Cursor::new("page-2").unwrap()),
        ))
    }

    async fn get_by_id(
        &self,
        _id: &MemoryId,
        _scope: &EffectiveScope,
    ) -> HubResult<Option<MemoryFact>> {
        Ok(None)
    }
}

#[derive(Default)]
struct InMemoryGrants {
    entries: Mutex<HashMap<TokenDigest, (ClientId, Grant)>>,
}

impl InMemoryGrants {
    fn insert(&self, digest: TokenDigest, client: &str, grant: Grant) {
        self.entries
            .lock()
            .unwrap()
            .insert(digest, (ClientId::new(client).unwrap(), grant));
    }

    fn revoke(&self, digest: &TokenDigest) {
        self.entries.lock().unwrap().remove(digest);
    }
}

#[async_trait]
impl GrantStore for InMemoryGrants {
    async fn by_token(&self, digest: &TokenDigest) -> HubResult<Option<(ClientId, Grant)>> {
        Ok(self.entries.lock().unwrap().get(digest).cloned())
    }
}

#[derive(Default)]
struct NoopAudit;

#[async_trait]
impl AuditLog for NoopAudit {
    async fn record(&self, _entry: AuditEntry) {}
}

fn sample_provenance() -> Provenance {
    Provenance {
        instance: InstanceId::new("inst-1").unwrap(),
        client: None,
        trust: Trust::Owner,
        observed_at: chrono::DateTime::from_timestamp(1_766_000_000, 0).unwrap(),
    }
}

struct TestHarness {
    app: axum::Router,
    grants: Arc<InMemoryGrants>,
    full_token: String,
    full_digest: TokenDigest,
    work_only_token: String,
    no_search_token: String,
}

impl TestHarness {
    fn new(degraded: bool, security: OriginHostPolicy) -> Self {
        let grants = Arc::new(InMemoryGrants::default());
        let (full_token, full_digest) = generate_bearer_token();
        let (work_only_token, work_digest) = generate_bearer_token();
        let (no_search_token, no_search_digest) = generate_bearer_token();

        grants.insert(
            full_digest,
            "claude",
            Grant::read_only(VaultSelector::all(), GrantableSensitivity::PERSONAL),
        );
        grants.insert(
            work_digest,
            "scoped-agent",
            Grant::read_only(
                VaultSelector::only([VaultId::new("work").unwrap()]),
                GrantableSensitivity::PERSONAL,
            ),
        );
        let no_search_grant = Grant::builder()
            .read_vaults(VaultSelector::all())
            .read_ceiling(Some(GrantableSensitivity::PERSONAL))
            .capabilities(CapabilitySet::single(Capability::Read))
            .build()
            .unwrap();
        grants.insert(no_search_digest, "read-only-no-search", no_search_grant);

        let hub = Hub::builder(
            InstanceId::new("inst-hub").unwrap(),
            ReadPorts {
                search: Arc::new(FakeSearch { degraded }),
                reader: Arc::new(FakeReader),
                recall: Arc::new(FakeRecall),
            },
            Arc::new(NoopAudit),
        )
        .build();
        let auth = Arc::new(BearerTokens::new(Arc::clone(&grants) as Arc<dyn GrantStore>));
        let app = router(hub, auth, security);

        Self {
            app,
            grants,
            full_token,
            full_digest,
            work_only_token,
            no_search_token,
        }
    }

    async fn post_mcp(
        &self,
        host: Option<&str>,
        origin: Option<&str>,
        auth_header: Option<&str>,
        protocol_version: Option<&str>,
        body: String,
    ) -> (StatusCode, axum::http::HeaderMap, String) {
        let mut builder = Request::builder().method("POST").uri("/mcp");
        builder = builder.header(header::CONTENT_TYPE, "application/json");
        if let Some(h) = host {
            builder = builder.header(header::HOST, h);
        }
        if let Some(o) = origin {
            builder = builder.header(header::ORIGIN, o);
        }
        if let Some(a) = auth_header {
            builder = builder.header(header::AUTHORIZATION, a);
        }
        if let Some(v) = protocol_version {
            builder = builder.header(MCP_PROTOCOL_VERSION_HEADER, v);
        }

        let req = builder.body(Body::from(body)).unwrap();
        let resp = self.app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let headers = resp.headers().clone();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        (status, headers, text)
    }

    async fn call_json(
        &self,
        token: &str,
        protocol_version: Option<&str>,
        payload: Value,
    ) -> (StatusCode, Value) {
        let auth = format!("Bearer {token}");
        let (status, _, text) = self
            .post_mcp(
                Some("127.0.0.1:7420"),
                None,
                Some(&auth),
                protocol_version,
                payload.to_string(),
            )
            .await;
        let json: Value = serde_json::from_str(&text).unwrap();
        (status, json)
    }
}

#[tokio::test]
async fn initializes_across_supported_versions_and_accepts_initialized_notification() {
    let h = TestHarness::new(false, OriginHostPolicy::loopback());

    for ver in ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"] {
        let (status, resp) = h
            .call_json(
                &h.full_token,
                None,
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "initialize",
                    "params": { "protocolVersion": ver }
                }),
            )
            .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(resp["result"]["protocolVersion"], ver);
        assert_eq!(resp["result"]["serverInfo"]["name"], "sourcework-hub");
        assert!(resp["result"]["capabilities"]["tools"].is_object());
        assert!(resp["result"]["capabilities"]["resources"].is_object());
        assert!(resp["result"]["capabilities"]["prompts"].is_object());
    }

    let (_, fallback) = h
        .call_json(
            &h.full_token,
            None,
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "initialize",
                "params": { "protocolVersion": "2099-01-01" }
            }),
        )
        .await;
    assert_eq!(fallback["result"]["protocolVersion"], "2025-11-25");

    let auth = format!("Bearer {}", h.full_token);
    let (status, _, body) = h
        .post_mcp(
            Some("localhost:7420"),
            None,
            Some(&auth),
            Some("2025-06-18"),
            json!({
                "jsonrpc": "2.0",
                "method": "notifications/initialized"
            })
            .to_string(),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert!(body.is_empty());
}

#[tokio::test]
async fn tools_list_exposes_read_only_schemas_and_annotations() {
    let h = TestHarness::new(false, OriginHostPolicy::loopback());
    let (status, resp) = h
        .call_json(
            &h.full_token,
            Some("2025-06-18"),
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let tools = resp["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 3);
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, vec!["search", "read", "recall"]);
    for tool in tools {
        assert_eq!(tool["annotations"]["readOnlyHint"], true);
        assert_eq!(tool["annotations"]["destructiveHint"], false);
        assert_eq!(tool["annotations"]["idempotentHint"], true);
        assert_eq!(tool["annotations"]["openWorldHint"], false);
        assert_eq!(tool["inputSchema"]["type"], "object");
        assert_eq!(tool["outputSchema"]["type"], "object");
    }
    assert!(tools[1]["inputSchema"]["properties"]["passageId"].is_object());
    assert!(tools[1]["inputSchema"]["properties"]["documentId"].is_object());

    // Pre-2025-06-18 revisions omit `outputSchema`.
    let (_, legacy_resp) = h
        .call_json(
            &h.full_token,
            Some("2025-03-26"),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        )
        .await;
    for tool in legacy_resp["result"]["tools"].as_array().unwrap() {
        assert!(tool.get("outputSchema").is_none());
    }
}

#[tokio::test]
async fn search_dual_version_rendering_degradation_and_policy_errors() {
    let h = TestHarness::new(false, OriginHostPolicy::loopback());

    let (status, v_new) = h
        .call_json(
            &h.full_token,
            Some("2025-06-18"),
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": { "name": "search", "arguments": { "query": "memory" } }
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v_new["result"]["isError"], false);
    assert!(v_new["result"]["structuredContent"]["items"].is_array());
    assert!(v_new["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Notes on Memory"));

    let (_, v_old) = h
        .call_json(
            &h.full_token,
            Some("2024-11-05"),
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": { "name": "search", "arguments": { "query": "memory" } }
            }),
        )
        .await;
    assert_eq!(v_old["result"]["isError"], false);
    assert!(v_old["result"].get("structuredContent").is_none());

    // Absent MCP-Protocol-Version header defaults to 2025-03-26 (no structuredContent).
    let (_, v_absent) = h
        .call_json(
            &h.full_token,
            None,
            json!({
                "jsonrpc": "2.0",
                "id": 20,
                "method": "tools/call",
                "params": { "name": "search", "arguments": { "query": "memory" } }
            }),
        )
        .await;
    assert_eq!(v_absent["result"]["isError"], false);
    assert!(v_absent["result"].get("structuredContent").is_none());

    let (_, forbidden_vault) = h
        .call_json(
            &h.work_only_token,
            Some("2025-06-18"),
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "search",
                    "arguments": { "query": "secret", "vaults": ["finance"] }
                }
            }),
        )
        .await;
    assert_eq!(forbidden_vault["result"]["isError"], true);
    assert_eq!(
        forbidden_vault["result"]["structuredContent"]["code"],
        "forbidden_vault"
    );

    let (_, forbidden_cap) = h
        .call_json(
            &h.no_search_token,
            Some("2025-06-18"),
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": { "name": "search", "arguments": { "query": "anything" } }
            }),
        )
        .await;
    assert_eq!(forbidden_cap["result"]["isError"], true);
    assert_eq!(
        forbidden_cap["result"]["structuredContent"]["code"],
        "forbidden_capability"
    );

    let degraded = TestHarness::new(true, OriginHostPolicy::loopback());
    let (_, deg_resp) = degraded
        .call_json(
            &degraded.full_token,
            Some("2025-06-18"),
            json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": { "name": "search", "arguments": { "query": "memory" } }
            }),
        )
        .await;
    assert_eq!(deg_resp["result"]["isError"], false);
    assert_eq!(
        deg_resp["result"]["structuredContent"]["degraded"],
        "embeddings_unavailable"
    );
    assert!(deg_resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("embeddings_unavailable"));
}

#[tokio::test]
async fn read_and_recall_success_and_domain_errors() {
    let h = TestHarness::new(false, OriginHostPolicy::loopback());

    let (_, read_ok) = h
        .call_json(
            &h.full_token,
            Some("2025-06-18"),
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": { "name": "read", "arguments": { "passageId": "passage-1" } }
            }),
        )
        .await;
    assert_eq!(read_ok["result"]["isError"], false);
    assert_eq!(
        read_ok["result"]["structuredContent"]["items"][0]["text"],
        "Full passage body."
    );

    let (_, read_missing) = h
        .call_json(
            &h.full_token,
            Some("2025-06-18"),
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": { "name": "read", "arguments": { "passageId": "out-of-scope-id" } }
            }),
        )
        .await;
    assert_eq!(read_missing["result"]["isError"], true);
    assert_eq!(
        read_missing["result"]["structuredContent"]["code"],
        "not_found"
    );

    let (_, recall_ok) = h
        .call_json(
            &h.full_token,
            Some("2025-06-18"),
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": { "name": "recall", "arguments": {} }
            }),
        )
        .await;
    assert_eq!(recall_ok["result"]["isError"], false);
    assert_eq!(
        recall_ok["result"]["structuredContent"]["nextCursor"],
        "page-2"
    );

    let (_, recall_bad_cursor) = h
        .call_json(
            &h.full_token,
            Some("2025-06-18"),
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": { "name": "recall", "arguments": { "cursor": "bad-cursor" } }
            }),
        )
        .await;
    assert_eq!(recall_bad_cursor["result"]["isError"], true);
    assert_eq!(
        recall_bad_cursor["result"]["structuredContent"]["code"],
        "invalid_cursor"
    );
}

#[tokio::test]
async fn auth_failures_are_identical_and_revocation_is_immediate() {
    let h = TestHarness::new(false, OriginHostPolicy::loopback());
    let ping = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_string();

    let (ok_status, _, _) = h
        .post_mcp(
            Some("127.0.0.1:7420"),
            None,
            Some(&format!("Bearer {}", h.full_token)),
            None,
            ping.clone(),
        )
        .await;
    assert_eq!(ok_status, StatusCode::OK);

    // Revoke the previously valid token; must fail on the very next request.
    h.grants.revoke(&h.full_digest);

    let missing = h
        .post_mcp(Some("127.0.0.1:7420"), None, None, None, ping.clone())
        .await;
    let malformed = h
        .post_mcp(
            Some("127.0.0.1:7420"),
            None,
            Some("Basic dXNlcjpwYXNz"),
            None,
            ping.clone(),
        )
        .await;
    let unknown = h
        .post_mcp(
            Some("127.0.0.1:7420"),
            None,
            Some("Bearer 0000000000000000000000000000000000000000000000000000000000000000"),
            None,
            ping.clone(),
        )
        .await;
    let revoked = h
        .post_mcp(
            Some("127.0.0.1:7420"),
            None,
            Some(&format!("Bearer {}", h.full_token)),
            None,
            ping,
        )
        .await;

    for (status, headers, body) in [&missing, &malformed, &unknown, &revoked] {
        assert_eq!(*status, StatusCode::UNAUTHORIZED);
        assert_eq!(
            headers
                .get(header::WWW_AUTHENTICATE)
                .and_then(|v| v.to_str().ok()),
            Some("Bearer")
        );
        assert_eq!(body, &missing.2);
    }
}

#[tokio::test]
async fn host_and_origin_guard_and_jsonrpc_protocol_errors() {
    let policy = OriginHostPolicy::loopback()
        .with_host("hub.example.com")
        .unwrap()
        .with_origin("https://app.example.com")
        .unwrap();
    let h = TestHarness::new(false, policy);
    let auth = format!("Bearer {}", h.full_token);
    let ping = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_string();

    let (bad_host, _, _) = h
        .post_mcp(Some("evil.example"), None, Some(&auth), None, ping.clone())
        .await;
    assert_eq!(bad_host, StatusCode::FORBIDDEN);

    let (missing_host, _, _) = h
        .post_mcp(None, None, Some(&auth), None, ping.clone())
        .await;
    assert_eq!(missing_host, StatusCode::FORBIDDEN);

    let (bad_origin, _, _) = h
        .post_mcp(
            Some("127.0.0.1:7420"),
            Some("https://evil.example"),
            Some(&auth),
            None,
            ping.clone(),
        )
        .await;
    assert_eq!(bad_origin, StatusCode::FORBIDDEN);

    let (ok_origin, _, _) = h
        .post_mcp(
            Some("hub.example.com"),
            Some("https://app.example.com"),
            Some(&auth),
            None,
            ping,
        )
        .await;
    assert_eq!(ok_origin, StatusCode::OK);

    let (parse_status, _, parse_body) = h
        .post_mcp(
            Some("127.0.0.1:7420"),
            None,
            Some(&auth),
            None,
            "{not-json".to_owned(),
        )
        .await;
    assert_eq!(parse_status, StatusCode::OK);
    let parse_json: Value = serde_json::from_str(&parse_body).unwrap();
    assert_eq!(parse_json["error"]["code"], -32700);

    let (_, unknown_method) = h
        .call_json(
            &h.full_token,
            Some("2025-06-18"),
            json!({ "jsonrpc": "2.0", "id": 9, "method": "no/such/method" }),
        )
        .await;
    assert_eq!(unknown_method["error"]["code"], -32601);

    let (_, bad_id) = h
        .call_json(
            &h.full_token,
            Some("2025-06-18"),
            json!({ "jsonrpc": "2.0", "id": true, "method": "ping" }),
        )
        .await;
    assert_eq!(bad_id["id"], Value::Null);
    assert_eq!(bad_id["error"]["code"], -32600);

    // Explicit `"id": null` is a JSON-RPC request (NOT a notification) and MUST receive a response.
    let (null_id_status, null_id_resp) = h
        .call_json(
            &h.full_token,
            Some("2025-06-18"),
            json!({ "jsonrpc": "2.0", "id": null, "method": "ping" }),
        )
        .await;
    assert_eq!(null_id_status, StatusCode::OK);
    assert_eq!(null_id_resp["id"], Value::Null);
    assert_eq!(null_id_resp["result"], json!({}));

    // Unauthenticated POST /mcp rejects with 401 BEFORE DefaultBodyLimit runs (> 1 MiB body).
    let (unauth_big_status, unauth_big_headers, _) = h
        .post_mcp(
            Some("127.0.0.1:7420"),
            None,
            None,
            None,
            " ".repeat(sourcework_mcp::MAX_JSONRPC_BODY_BYTES + 1024),
        )
        .await;
    assert_eq!(unauth_big_status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        unauth_big_headers
            .get(header::WWW_AUTHENTICATE)
            .and_then(|v| v.to_str().ok()),
        Some("Bearer")
    );

    let (_, blank_doc) = h
        .call_json(
            &h.full_token,
            Some("2025-06-18"),
            json!({
                "jsonrpc": "2.0",
                "id": 10,
                "method": "tools/call",
                "params": { "name": "read", "arguments": { "documentId": "   " } }
            }),
        )
        .await;
    assert_eq!(blank_doc["error"]["code"], -32602);

    let health_req = Request::builder()
        .method("GET")
        .uri("/health")
        .header(header::HOST, "127.0.0.1:7420")
        .body(Body::empty())
        .unwrap();
    let health_resp = h.app.clone().oneshot(health_req).await.unwrap();
    assert_eq!(health_resp.status(), StatusCode::OK);
}

#[tokio::test]
async fn cors_preflight_and_allowlisted_origin_headers() {
    let policy = OriginHostPolicy::loopback()
        .with_host("hub.example.com")
        .unwrap()
        .with_origin("https://app.example.com")
        .unwrap();
    let h = TestHarness::new(false, policy);
    let auth = format!("Bearer {}", h.full_token);
    let ping = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_string();

    // 1. Allowlisted OPTIONS preflight succeeds with 204 No Content without Authorization.
    let preflight_req = Request::builder()
        .method("OPTIONS")
        .uri("/mcp")
        .header(header::HOST, "hub.example.com")
        .header(header::ORIGIN, "https://app.example.com")
        .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
        .header(
            header::ACCESS_CONTROL_REQUEST_HEADERS,
            "Authorization, Content-Type",
        )
        .body(Body::empty())
        .unwrap();
    let preflight_resp = h.app.clone().oneshot(preflight_req).await.unwrap();
    assert_eq!(preflight_resp.status(), StatusCode::NO_CONTENT);
    let pf_headers = preflight_resp.headers();
    assert_eq!(
        pf_headers
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .and_then(|v| v.to_str().ok()),
        Some("https://app.example.com")
    );
    assert_eq!(
        pf_headers
            .get(header::ACCESS_CONTROL_ALLOW_METHODS)
            .and_then(|v| v.to_str().ok()),
        Some("GET, POST, PUT, DELETE, OPTIONS")
    );
    let allow_headers = pf_headers
        .get(header::ACCESS_CONTROL_ALLOW_HEADERS)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    for required in [
        "Authorization",
        "Content-Type",
        "Accept",
        "Mcp-Session-Id",
        "Last-Event-ID",
    ] {
        assert!(
            allow_headers.contains(required),
            "Access-Control-Allow-Headers `{allow_headers}` missing `{required}`"
        );
    }
    assert_eq!(
        pf_headers
            .get(header::ACCESS_CONTROL_MAX_AGE)
            .and_then(|v| v.to_str().ok()),
        Some("600")
    );
    assert_eq!(
        pf_headers.get(header::VARY).and_then(|v| v.to_str().ok()),
        Some("Origin")
    );
    let pf_body = preflight_resp
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes();
    assert!(pf_body.is_empty());

    // 2. Disallowed OPTIONS preflight is rejected with 403 Forbidden and no ACAO header.
    let bad_preflight_req = Request::builder()
        .method("OPTIONS")
        .uri("/mcp")
        .header(header::HOST, "hub.example.com")
        .header(header::ORIGIN, "https://evil.example.com")
        .body(Body::empty())
        .unwrap();
    let bad_preflight_resp = h.app.clone().oneshot(bad_preflight_req).await.unwrap();
    assert_eq!(bad_preflight_resp.status(), StatusCode::FORBIDDEN);
    assert!(bad_preflight_resp
        .headers()
        .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
        .is_none());

    // 3. Allowlisted POST returns Access-Control-Allow-Origin (exact origin, never *) + Vary: Origin.
    let (post_status, post_headers, _) = h
        .post_mcp(
            Some("hub.example.com"),
            Some("https://app.example.com"),
            Some(&auth),
            None,
            ping.clone(),
        )
        .await;
    assert_eq!(post_status, StatusCode::OK);
    assert_eq!(
        post_headers
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .and_then(|v| v.to_str().ok()),
        Some("https://app.example.com")
    );
    assert_eq!(
        post_headers.get(header::VARY).and_then(|v| v.to_str().ok()),
        Some("Origin")
    );

    // 4. Unauthenticated POST from an allowlisted origin still carries ACAO + Vary: Origin on 401.
    let (unauth_status, unauth_headers, _) = h
        .post_mcp(
            Some("hub.example.com"),
            Some("https://app.example.com"),
            None,
            None,
            ping.clone(),
        )
        .await;
    assert_eq!(unauth_status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        unauth_headers
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .and_then(|v| v.to_str().ok()),
        Some("https://app.example.com")
    );
    assert_eq!(
        unauth_headers
            .get(header::VARY)
            .and_then(|v| v.to_str().ok()),
        Some("Origin")
    );

    // 5. Request without Origin header emits no Access-Control-Allow-Origin header.
    let (no_origin_status, no_origin_headers, _) = h
        .post_mcp(Some("127.0.0.1:7420"), None, Some(&auth), None, ping)
        .await;
    assert_eq!(no_origin_status, StatusCode::OK);
    assert!(no_origin_headers
        .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
        .is_none());
}

#[tokio::test]
async fn resources_and_prompts_wire_through_hub_read_ports_and_respect_grants() {
    let h = TestHarness::new(false, OriginHostPolicy::loopback());

    // resources/list & resources/templates/list
    let (status, list_res) = h
        .call_json(
            &h.full_token,
            Some("2025-11-25"),
            json!({ "jsonrpc": "2.0", "id": 1, "method": "resources/list" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        list_res["result"]["resources"][0]["uri"],
        "sourcework://memories"
    );

    let (_, tmpl_res) = h
        .call_json(
            &h.full_token,
            Some("2025-11-25"),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "resources/templates/list" }),
        )
        .await;
    let templates = tmpl_res["result"]["resourceTemplates"].as_array().unwrap();
    assert_eq!(templates.len(), 3);

    // resources/read for memories & passage
    let (_, read_mem) = h
        .call_json(
            &h.full_token,
            Some("2025-11-25"),
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "resources/read",
                "params": { "uri": "sourcework://memories" }
            }),
        )
        .await;
    assert!(read_mem["result"]["contents"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Prefers Rust over Go"));

    let (_, read_passage) = h
        .call_json(
            &h.full_token,
            Some("2025-11-25"),
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "resources/read",
                "params": { "uri": "sourcework://passage/passage-1" }
            }),
        )
        .await;
    assert!(read_passage["result"]["contents"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Full passage body."));

    let (_, read_missing) = h
        .call_json(
            &h.full_token,
            Some("2025-11-25"),
            json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "resources/read",
                "params": { "uri": "sourcework://passage/missing" }
            }),
        )
        .await;
    assert_eq!(read_missing["error"]["code"], RESOURCE_NOT_FOUND);

    // Scoped client cannot read memories of an ungranted vault.
    let (_, forbidden_vault) = h
        .call_json(
            &h.work_only_token,
            Some("2025-11-25"),
            json!({
                "jsonrpc": "2.0",
                "id": 6,
                "method": "resources/read",
                "params": { "uri": "sourcework://vault/finance/memories" }
            }),
        )
        .await;
    assert_eq!(forbidden_vault["error"]["code"], -32602);

    // prompts/list & prompts/get
    let (_, prompts_list) = h
        .call_json(
            &h.full_token,
            Some("2025-11-25"),
            json!({ "jsonrpc": "2.0", "id": 7, "method": "prompts/list" }),
        )
        .await;
    let prompt_names: Vec<&str> = prompts_list["result"]["prompts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        prompt_names,
        vec!["search-library", "recall-context", "review-source"]
    );

    let (_, prompt_res) = h
        .call_json(
            &h.full_token,
            Some("2025-11-25"),
            json!({
                "jsonrpc": "2.0",
                "id": 8,
                "method": "prompts/get",
                "params": {
                    "name": "search-library",
                    "arguments": { "query": "memory architecture" }
                }
            }),
        )
        .await;
    assert_eq!(prompt_res["result"]["messages"][0]["role"], "user");
    assert!(prompt_res["result"]["messages"][0]["content"]["text"]
        .as_str()
        .unwrap()
        .contains("Notes on Memory"));

    let (_, recall_prompt) = h
        .call_json(
            &h.full_token,
            Some("2025-11-25"),
            json!({
                "jsonrpc": "2.0",
                "id": 9,
                "method": "prompts/get",
                "params": { "name": "recall-context" }
            }),
        )
        .await;
    assert!(recall_prompt["result"]["messages"][0]["content"]["text"]
        .as_str()
        .unwrap()
        .contains("Prefers Rust over Go"));

    let (_, missing_arg) = h
        .call_json(
            &h.full_token,
            Some("2025-11-25"),
            json!({
                "jsonrpc": "2.0",
                "id": 10,
                "method": "prompts/get",
                "params": { "name": "search-library", "arguments": {} }
            }),
        )
        .await;
    assert_eq!(missing_arg["error"]["code"], -32602);
}

#[tokio::test]
async fn notifications_cancelled_aborts_active_request_for_matching_client_only() {
    struct BlockingSearch {
        started: Arc<tokio::sync::Notify>,
        release: Arc<tokio::sync::Notify>,
    }

    #[async_trait]
    impl PassageSearch for BlockingSearch {
        async fn search(
            &self,
            _q: &PassageQuery,
            _scope: &EffectiveScope,
        ) -> HubResult<SearchPage<Passage>> {
            self.started.notify_one();
            self.release.notified().await;
            Ok(SearchPage::ok(Vec::new()))
        }
    }

    let started = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let grants = Arc::new(InMemoryGrants::default());
    let (tok_a, digest_a) = generate_bearer_token();
    let (tok_b, digest_b) = generate_bearer_token();
    grants.insert(
        digest_a,
        "client-a",
        Grant::read_only(VaultSelector::all(), GrantableSensitivity::PERSONAL),
    );
    grants.insert(
        digest_b,
        "client-b",
        Grant::read_only(VaultSelector::all(), GrantableSensitivity::PERSONAL),
    );

    let hub = Hub::builder(
        InstanceId::new("inst-hub").unwrap(),
        ReadPorts {
            search: Arc::new(BlockingSearch {
                started: Arc::clone(&started),
                release: Arc::clone(&release),
            }),
            reader: Arc::new(FakeReader),
            recall: Arc::new(FakeRecall),
        },
        Arc::new(NoopAudit),
    )
    .build();
    let auth = Arc::new(BearerTokens::new(Arc::clone(&grants) as Arc<dyn GrantStore>));
    let app = router(hub, auth, OriginHostPolicy::loopback());

    let app_for_req = app.clone();
    let auth_a = format!("Bearer {tok_a}");
    let slow_req = tokio::spawn(async move {
        let req = Request::builder()
            .method("POST")
            .uri("/mcp")
            .header(header::HOST, "127.0.0.1:7420")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, auth_a)
            .header(MCP_PROTOCOL_VERSION_HEADER, "2025-11-25")
            .body(Body::from(
                json!({
                    "jsonrpc": "2.0",
                    "id": "req-cancel-1",
                    "method": "tools/call",
                    "params": { "name": "search", "arguments": { "query": "slow" } }
                })
                .to_string(),
            ))
            .unwrap();
        let resp = app_for_req.oneshot(req).await.unwrap();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        serde_json::from_slice::<Value>(&bytes).unwrap()
    });

    started.notified().await;

    // Client B cannot cancel client A's request.
    let wrong_cancel = Request::builder()
        .method("POST")
        .uri("/mcp")
        .header(header::HOST, "127.0.0.1:7420")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {tok_b}"))
        .header(MCP_PROTOCOL_VERSION_HEADER, "2025-11-25")
        .body(Body::from(
            json!({
                "jsonrpc": "2.0",
                "method": "notifications/cancelled",
                "params": { "requestId": "req-cancel-1" }
            })
            .to_string(),
        ))
        .unwrap();
    let wrong_resp = app.clone().oneshot(wrong_cancel).await.unwrap();
    assert_eq!(wrong_resp.status(), StatusCode::ACCEPTED);
    tokio::task::yield_now().await;
    assert!(!slow_req.is_finished());

    // Client A cancels its own request and receives REQUEST_CANCELLED immediately.
    let cancel_req = Request::builder()
        .method("POST")
        .uri("/mcp")
        .header(header::HOST, "127.0.0.1:7420")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {tok_a}"))
        .header(MCP_PROTOCOL_VERSION_HEADER, "2025-11-25")
        .body(Body::from(
            json!({
                "jsonrpc": "2.0",
                "method": "notifications/cancelled",
                "params": { "requestId": "req-cancel-1", "reason": "user aborted" }
            })
            .to_string(),
        ))
        .unwrap();
    let cancel_resp = app.clone().oneshot(cancel_req).await.unwrap();
    assert_eq!(cancel_resp.status(), StatusCode::ACCEPTED);

    let cancelled_body = tokio::time::timeout(std::time::Duration::from_secs(2), slow_req)
        .await
        .expect("cancelled request must finish promptly")
        .unwrap();
    assert_eq!(cancelled_body["id"], "req-cancel-1");
    assert_eq!(cancelled_body["error"]["code"], REQUEST_CANCELLED);
}

#[tokio::test]
async fn resources_and_prompts_paginate_all_pages_enforce_budget_and_canonicalize_uri() {
    struct MultiPageReader;

    #[async_trait]
    impl SourceReader for MultiPageReader {
        async fn read(
            &self,
            at: &SourceRef,
            cursor: Option<&Cursor>,
            _scope: &EffectiveScope,
        ) -> HubResult<ListPage<SourceText>> {
            match at {
                SourceRef::Document { id } if id == "multi-doc" => {
                    let (pid, body, next) = match cursor.map(Cursor::as_str) {
                        None => ("p-1", "Page one body.", Some("cur-2")),
                        Some("cur-2") => ("p-2", "Page two body.", Some("cur-3")),
                        Some("cur-3") => ("p-3", "Page three body.", None),
                        _ => return Err(HubError::InvalidCursor),
                    };
                    Ok(ListPage::new(
                        vec![SourceText {
                            id: PassageId::new(pid).unwrap(),
                            document: DocumentRef {
                                id: id.clone(),
                                title: "Multi Page Spec".to_owned(),
                                path_or_url: None,
                            },
                            locator: Locator::default(),
                            text: body.to_owned(),
                            vaults: vec![VaultId::new("work").unwrap()],
                            provenance: sample_provenance(),
                        }],
                        next.map(|c| Cursor::new(c).unwrap()),
                    ))
                }
                SourceRef::Document { id } if id == "huge-doc" => {
                    let step = cursor
                        .and_then(|c| c.as_str().parse::<usize>().ok())
                        .unwrap_or(0);
                    Ok(ListPage::new(
                        vec![SourceText {
                            id: PassageId::new(format!("huge-{step}")).unwrap(),
                            document: DocumentRef {
                                id: id.clone(),
                                title: "Huge Spec".to_owned(),
                                path_or_url: None,
                            },
                            locator: Locator::default(),
                            text: "X".repeat(300 * 1024),
                            vaults: vec![VaultId::new("work").unwrap()],
                            provenance: sample_provenance(),
                        }],
                        Some(Cursor::new(format!("{}", step + 1)).unwrap()),
                    ))
                }
                _ => Err(HubError::NotFound),
            }
        }
    }

    struct MultiPageRecall;

    #[async_trait]
    impl MemoryRecall for MultiPageRecall {
        async fn recall(
            &self,
            q: &RecallQuery,
            _scope: &EffectiveScope,
        ) -> HubResult<ListPage<MemoryFact>> {
            let (id, statement, next) = match q.cursor.as_ref().map(Cursor::as_str) {
                None => ("mem-1", "First remembered fact.", Some("mem-p2")),
                Some("mem-p2") => ("mem-2", "Second remembered fact.", None),
                _ => return Err(HubError::InvalidCursor),
            };
            Ok(ListPage::new(
                vec![MemoryFact {
                    id: MemoryId::new(id).unwrap(),
                    statement: statement.to_owned(),
                    kind: FactKind::Preference,
                    scope: FactScope::Personal,
                    validity: Validity::default(),
                    evidence: Vec::new(),
                    provenance: sample_provenance(),
                }],
                next.map(|c| Cursor::new(c).unwrap()),
            ))
        }

        async fn get_by_id(
            &self,
            _id: &MemoryId,
            _scope: &EffectiveScope,
        ) -> HubResult<Option<MemoryFact>> {
            Ok(None)
        }
    }

    let grants = Arc::new(InMemoryGrants::default());
    let (token, digest) = generate_bearer_token();
    grants.insert(
        digest,
        "reader-client",
        Grant::read_only(VaultSelector::all(), GrantableSensitivity::PERSONAL),
    );
    let hub = Hub::builder(
        InstanceId::new("inst-hub").unwrap(),
        ReadPorts {
            search: Arc::new(FakeSearch { degraded: false }),
            reader: Arc::new(MultiPageReader),
            recall: Arc::new(MultiPageRecall),
        },
        Arc::new(NoopAudit),
    )
    .build();
    let auth = Arc::new(BearerTokens::new(Arc::clone(&grants) as Arc<dyn GrantStore>));
    let app = router(hub, auth, OriginHostPolicy::loopback());

    let call = |payload: Value| {
        let app = app.clone();
        let auth_hdr = format!("Bearer {token}");
        async move {
            let req = Request::builder()
                .method("POST")
                .uri("/mcp")
                .header(header::HOST, "127.0.0.1:7420")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, auth_hdr)
                .header(MCP_PROTOCOL_VERSION_HEADER, "2025-11-25")
                .body(Body::from(payload.to_string()))
                .unwrap();
            let resp = app.oneshot(req).await.unwrap();
            let bytes = resp.into_body().collect().await.unwrap().to_bytes();
            serde_json::from_slice::<Value>(&bytes).unwrap()
        }
    };

    // 1. Multi-page document resource reads all 3 pages and echoes trimmed canonical URI.
    let doc_res = call(json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "resources/read",
        "params": { "uri": "  sourcework://document/multi-doc  " }
    }))
    .await;
    assert_eq!(
        doc_res["result"]["contents"][0]["uri"],
        "sourcework://document/multi-doc"
    );
    let doc_text = doc_res["result"]["contents"][0]["text"].as_str().unwrap();
    assert!(doc_text.contains("Page one body."));
    assert!(doc_text.contains("Page two body."));
    assert!(doc_text.contains("Page three body."));
    assert!(!doc_text.contains("truncated"));

    // 2. Multi-page memories resource and review-source/recall-context prompts read all pages.
    let mem_res = call(json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "resources/read",
        "params": { "uri": "sourcework://memories" }
    }))
    .await;
    let mem_text = mem_res["result"]["contents"][0]["text"].as_str().unwrap();
    assert!(mem_text.contains("First remembered fact."));
    assert!(mem_text.contains("Second remembered fact."));

    let prompt_doc = call(json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "prompts/get",
        "params": { "name": "review-source", "arguments": { "documentId": "multi-doc" } }
    }))
    .await;
    let prompt_doc_text = prompt_doc["result"]["messages"][0]["content"]["text"]
        .as_str()
        .unwrap();
    assert!(prompt_doc_text.contains("Page one body."));
    assert!(prompt_doc_text.contains("Page three body."));

    let prompt_mem = call(json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "prompts/get",
        "params": { "name": "recall-context" }
    }))
    .await;
    let prompt_mem_text = prompt_mem["result"]["messages"][0]["content"]["text"]
        .as_str()
        .unwrap();
    assert!(prompt_mem_text.contains("First remembered fact."));
    assert!(prompt_mem_text.contains("Second remembered fact."));

    // 3. Oversized multi-page document caps at MAX_RESOURCE_TEXT_BYTES with explicit nextCursor notice.
    let huge_res = call(json!({
        "jsonrpc": "2.0",
        "id": 5,
        "method": "resources/read",
        "params": { "uri": "sourcework://document/huge-doc" }
    }))
    .await;
    let huge_text = huge_res["result"]["contents"][0]["text"].as_str().unwrap();
    assert!(huge_text.contains("truncated at"));
    assert!(huge_text.contains("nextCursor: 2"));

    // 4. Malformed URIs (userinfo / trailing slash / empty segments) rejected with -32602.
    for bad in [
        "sourcework://user:pass@document/multi-doc",
        "sourcework://document/multi-doc/",
        "sourcework://document///multi-doc",
    ] {
        let bad_res = call(json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "resources/read",
            "params": { "uri": bad }
        }))
        .await;
        assert_eq!(
            bad_res["error"]["code"], -32602,
            "expected -32602 for {bad}"
        );
    }
}
