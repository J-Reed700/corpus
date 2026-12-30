//! The passages a saved answer was given, read back from its `metadata`.

use serde::de::IgnoredAny;
use serde::Deserialize;
use serde_json::Value;
use sourcework_core::application::contracts::sources::SourceDto;
use sourcework_core::shared::json_fields::fields_of;

/// The sources saved in `metadata`, in order. One that cannot be read is left
/// out.
pub(super) fn read(metadata: &str) -> Vec<SourceDto> {
    from_fields(&fields_of(metadata, &["sources"]))
}

/// The sources in an already-extracted metadata object, in order. One that
/// cannot be read is left out.
pub(super) fn from_fields(fields: &Value) -> Vec<SourceDto> {
    fields
        .get("sources")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|source| SourceDto::deserialize(source).ok())
        .collect()
}

/// Whether a source in `metadata` is a web page saved without its archived
/// text, or cannot be told apart from one. Reads no passage.
pub(super) fn may_lack_a_page(metadata: &str) -> bool {
    #[derive(Deserialize)]
    struct Saved {
        #[serde(default)]
        sources: Vec<Origin>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Origin {
        file_path: String,
        web_snapshot: Option<IgnoredAny>,
    }
    serde_json::from_str::<Saved>(metadata).map_or(true, |saved| {
        saved
            .sources
            .iter()
            .any(|source| source.web_snapshot.is_none() && is_web_page(&source.file_path))
    })
}

/// Whether a source's `file_path` is the address of a web page.
pub(super) fn is_web_page(file_path: &str) -> bool {
    let path = file_path.trim();
    path.starts_with("https://") || path.starts_with("http://")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn saved(file_path: &str, web_snapshot: Value) -> Value {
        json!({
            "documentId": "d", "chunkId": "c", "content": "a passage", "score": 0.5,
            "fileName": "f", "filePath": file_path, "mimeType": "text/html",
            "category": "Web", "fileSizeBytes": 1, "modifiedAt": "", "webSnapshot": web_snapshot,
        })
    }

    #[test]
    fn a_source_that_cannot_be_read_does_not_hide_the_others() {
        let metadata = json!({"sources": [{"documentId": 7}, saved("/a.md", Value::Null)]});

        let read = read(&metadata.to_string());

        assert_eq!(read.len(), 1);
        assert_eq!(read[0].content, "a passage");
    }

    #[test]
    fn only_a_web_page_without_its_text_may_lack_a_page() {
        let page = json!({
            "url": "https://a.example", "title": null, "text": "t", "fetchedAt": "",
            "truncated": false,
        });
        let lacks = |source: Value| may_lack_a_page(&json!({"sources": [source]}).to_string());

        assert!(lacks(saved("https://a.example", Value::Null)));
        assert!(!lacks(saved("https://a.example", page)));
        assert!(!lacks(saved("/notes/a.md", Value::Null)));
        assert!(!may_lack_a_page(r#"{"attachments": ["a.pdf"]}"#));
        // One unreadable source must not keep the others from getting their page.
        assert!(lacks(json!({"documentId": 7})));
    }
}
