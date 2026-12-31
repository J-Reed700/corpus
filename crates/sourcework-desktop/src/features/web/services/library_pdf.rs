//! Reads the text of a PDF found on the web with the extractor the library
//! indexes PDFs with, so a PDF reads the same wherever it came from.

use sourcework_core::shared::error::{AppError, Result};

use crate::features::indexing::engine::extraction::ContentExtractor;
use crate::features::web::traits::PdfTextExtractor;

pub struct LibraryPdf;

#[async_trait::async_trait]
impl PdfTextExtractor for LibraryPdf {
    async fn extract_pdf_text(&self, pdf_bytes: Vec<u8>) -> Result<String> {
        // The extractor reads files, so the bytes are held in one while it runs.
        let file = tokio::task::spawn_blocking(move || -> std::io::Result<tempfile::TempPath> {
            let mut file = tempfile::Builder::new().suffix(".pdf").tempfile()?;
            std::io::Write::write_all(&mut file, &pdf_bytes)?;
            Ok(file.into_temp_path())
        })
        .await
        .map_err(|error| AppError::Other(format!("Could not hold the PDF to read it: {error}")))?
        .map_err(|error| {
            tracing::warn!(%error, "Could not write a downloaded PDF to a temporary file");
            AppError::ForUser(
                "Could not hold the PDF to read it. Check that there is free disk space.".into(),
            )
        })?;
        let extracted = ContentExtractor::new()
            .extract_from_file(&file)
            .await
            .map_err(|error| {
                tracing::warn!(%error, "Could not extract the text of a downloaded PDF");
                AppError::ForUser("Could not read the PDF's text.".into())
            })?;
        Ok(extracted.text.trim().to_string())
    }
}

#[cfg(test)]
#[path = "library_pdf_tests.rs"]
mod tests;
