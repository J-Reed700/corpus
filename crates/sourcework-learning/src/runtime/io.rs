//! Shared async pipe draining utilities for Learning Studio runtimes.

use tokio::io::{AsyncRead, AsyncReadExt};

/// Drains `reader` to EOF while retaining at most `limit` bytes in memory.
///
/// Continues reading after `limit` is reached so a child process writing
/// verbose output cannot deadlock on a full OS pipe buffer. Returns the
/// retained bytes and whether any trailing bytes were discarded.
pub(crate) async fn bounded_read<R: AsyncRead + Unpin>(
    mut reader: R,
    limit: usize,
) -> std::io::Result<(Vec<u8>, bool)> {
    let mut output = Vec::with_capacity(limit.min(16 * 1024));
    let mut chunk = [0u8; 8 * 1024];
    let mut truncated = false;
    loop {
        let read = reader.read(&mut chunk).await?;
        if read == 0 {
            break;
        }
        let remaining = limit.saturating_sub(output.len());
        if let Some(retained) = chunk.get(..read.min(remaining)) {
            output.extend_from_slice(retained);
        }
        if read > remaining {
            truncated = true;
            // Keep draining so a child cannot deadlock on a full pipe.
        }
    }
    Ok((output, truncated))
}
