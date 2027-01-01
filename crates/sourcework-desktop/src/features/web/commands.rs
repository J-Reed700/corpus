//! Thin commands for ingesting, previewing and extracting web content.

use crate::features::web::dto::{GetUrlPreviewRequestDto, UrlPreviewDto};
use crate::interfaces::di::states::WebState;
use serde::{Deserialize, Serialize};
use sourcework_core::application::contracts::web::{CleanArticle, UrlPreview};
use sourcework_core::shared::error::AppError;
use tauri::State;

mod ingest;

pub use ingest::{ingest_web_url, WebIngestResponse};

/// A web page as the reader shows it.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WebPageDto {
    /// The URL after redirects.
    pub url: String,
    /// Page title, when the page gave one.
    pub title: Option<String>,
    /// Extracted article text — the same text the model was given.
    pub text: String,
    pub word_count: u32,
    /// RFC 3339. When the text was actually fetched, not when it was served.
    pub fetched_at: String,
    /// True when this came out of the page cache rather than off the network.
    pub from_cache: bool,
}

/// Reads a web page for the reader pane through the same fetch path the
/// model's `fetch_url_content` uses, so a page the turn already read comes
/// from the page cache: the reader shows the text the model read.
///
/// # Errors
///
/// An invalid or blocked URL, or a failed fetch.
#[tracing::instrument(skip(state), fields(url = %url))]
pub async fn read_web_page(
    url: String,
    state: State<'_, WebState>,
) -> Result<WebPageDto, AppError> {
    let read = match state.web_service.read_page(&url).await {
        Ok(read) => read,
        Err(e) => {
            return Err(e);
        }
    };

    Ok(WebPageDto {
        url: read.output.url,
        title: read.output.title,
        text: read.output.content,
        word_count: u32::try_from(read.output.word_count).unwrap_or(u32::MAX),
        fetched_at: read.fetched_at.to_rfc3339(),
        from_cache: read.output.from_cache,
    })
}

fn preview_dto_to_contract(preview: UrlPreviewDto) -> UrlPreview {
    UrlPreview {
        url: preview.url,
        title: preview.title,
        description: preview.description,
        site_name: preview.site_name,
        image: preview.image,
        author: preview.author,
        published_date: preview.published_date,
        word_count: preview.word_count,
        reading_time_minutes: preview.reading_time_minutes,
        language: preview.language,
        content_type: preview.content_type,
        keywords: preview.keywords,
    }
}

/// A URL's metadata preview (OpenGraph, Schema.org and HTML meta tags),
/// without indexing its content.
#[tracing::instrument(skip(state), fields(url = %url))]
pub async fn fetch_url_preview(
    url: String,
    state: State<'_, WebState>,
) -> Result<UrlPreview, AppError> {
    let preview = state
        .get_url_preview_use_case
        .execute(GetUrlPreviewRequestDto { url: url.clone() })
        .await?;

    Ok(preview_dto_to_contract(preview))
}

/// A web page's clean article content, via Mozilla's Readability algorithm.
#[tracing::instrument(skip(state), fields(url = %url))]
pub async fn extract_article(
    url: String,
    state: State<'_, WebState>,
) -> Result<CleanArticle, AppError> {
    let article = match state
        .article_extractor_service
        .extract_article_from_url(&url)
        .await
    {
        Ok(article) => article,
        Err(e) => {
            return Err(e);
        }
    };

    Ok(article)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_dto_to_contract_preserves_all_metadata_fields() {
        let published = chrono::DateTime::parse_from_rfc3339("2026-07-01T12:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let dto = UrlPreviewDto {
            url: "https://example.com/post".to_string(),
            title: "Post Title".to_string(),
            description: Some("Summary".to_string()),
            image: Some("https://example.com/og.png".to_string()),
            site_name: Some("Example".to_string()),
            author: Some("Ada Lovelace".to_string()),
            published_date: Some(published),
            word_count: 1200,
            reading_time_minutes: 6,
            language: Some("en".to_string()),
            content_type: Some("article".to_string()),
            keywords: vec!["math".to_string(), "engines".to_string()],
        };

        let preview = preview_dto_to_contract(dto);
        assert_eq!(preview.url, "https://example.com/post");
        assert_eq!(preview.title, "Post Title");
        assert_eq!(preview.description.as_deref(), Some("Summary"));
        assert_eq!(preview.image.as_deref(), Some("https://example.com/og.png"));
        assert_eq!(preview.site_name.as_deref(), Some("Example"));
        assert_eq!(preview.author.as_deref(), Some("Ada Lovelace"));
        assert_eq!(preview.published_date, Some(published));
        assert_eq!(preview.word_count, 1200);
        assert_eq!(preview.reading_time_minutes, 6);
        assert_eq!(preview.language.as_deref(), Some("en"));
        assert_eq!(preview.content_type.as_deref(), Some("article"));
        assert_eq!(preview.keywords, vec!["math", "engines"]);
    }
}
