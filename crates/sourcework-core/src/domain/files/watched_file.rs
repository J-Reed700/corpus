//! A file in a folder the user asked Sourcework to watch, and when it is due to
//! be read.

/// A file's size and modification time: a change to either means its content
/// may have changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    pub size_bytes: u64,
    /// Milliseconds since the Unix epoch; negative before it.
    pub modified_ms: i64,
}

/// A watched file as it was when Sourcework last read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadFile {
    pub stamp: FileStamp,
    /// The document it became, or `None` while it has held nothing to index.
    pub document_id: Option<String>,
}

impl ReadFile {
    /// Whether a file stamped `now` should be read, given what is on record
    /// about it: one that is new, or has changed since.
    pub fn is_due(on_record: Option<&Self>, now: FileStamp) -> bool {
        on_record.is_none_or(|read| read.stamp != now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEFORE: FileStamp = FileStamp {
        size_bytes: 10,
        modified_ms: 1_000,
    };
    const AFTER: FileStamp = FileStamp {
        size_bytes: 10,
        modified_ms: 2_000,
    };

    #[test]
    fn a_file_is_due_until_it_has_been_read_and_again_once_it_changes() {
        let read = ReadFile {
            stamp: BEFORE,
            document_id: Some("doc".into()),
        };

        assert!(ReadFile::is_due(None, BEFORE));
        assert!(!ReadFile::is_due(Some(&read), BEFORE));
        assert!(ReadFile::is_due(Some(&read), AFTER));
    }
}
