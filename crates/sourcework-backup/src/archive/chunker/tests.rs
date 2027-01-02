use std::collections::{HashMap, HashSet};
use std::io::{self, Cursor, Read};

use super::*;

fn synthetic_bytes(len: usize, seed: u64) -> Vec<u8> {
    let mut state = seed;
    let mut out = Vec::with_capacity(len);
    for _ in 0..len {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        out.push((state >> 56) as u8);
    }
    out
}

/// Reader wrapper that limits every `read()` call to a tiny awkward chunk size
/// to prove `chunk_reader` never depends on upstream framing boundaries.
struct ShortReader<R> {
    inner: R,
    step: usize,
}

impl<R: Read> Read for ShortReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let cap = buf.len().min(self.step);
        self.inner.read(&mut buf[..cap])
    }
}

#[test]
fn chunking_is_deterministic_and_respects_physical_size_bounds() {
    let cfg = ChunkingConfig::new(1024, 4096, 16384).unwrap();
    let data = synthetic_bytes(256 * 1024, 0xCAFE_BABE);

    let first: Vec<(u64, usize, String)> = chunk_slice(&data, cfg)
        .map(|c| (c.offset, c.data.len(), sha256_hex(c.data)))
        .collect();
    let second: Vec<(u64, usize, String)> = chunk_slice(&data, cfg)
        .map(|c| (c.offset, c.data.len(), sha256_hex(c.data)))
        .collect();

    assert_eq!(first, second);
    assert!(
        first.len() >= 16,
        "expected multiple chunks, got {}",
        first.len()
    );

    let mut reconstructed = Vec::new();
    for (idx, chunk) in chunk_slice(&data, cfg).enumerate() {
        let is_last = idx + 1 == first.len();
        if !is_last {
            assert!(
                chunk.data.len() >= cfg.min_size() && chunk.data.len() <= cfg.max_size(),
                "chunk {idx} length {} outside {}..={}",
                chunk.data.len(),
                cfg.min_size(),
                cfg.max_size()
            );
        } else {
            assert!(chunk.data.len() <= cfg.max_size());
        }
        reconstructed.extend_from_slice(chunk.data);
    }
    assert_eq!(reconstructed, data);
}

#[test]
fn fastcdc_preserves_downstream_chunks_after_middle_insertion() {
    let cfg = ChunkingConfig::new(2048, 8192, 32768).unwrap();
    let original = synthetic_bytes(512 * 1024, 0xDEAD_BEEF);

    let mut modified = Vec::with_capacity(original.len() + 37);
    let split = original.len() / 2;
    modified.extend_from_slice(&original[..split]);
    modified.extend_from_slice(b"inserted-37-bytes-to-shift-all-offset");
    modified.extend_from_slice(&original[split..]);

    let orig_hashes: HashSet<String> = chunk_slice(&original, cfg)
        .map(|c| sha256_hex(c.data))
        .collect();
    let mod_chunks: Vec<String> = chunk_slice(&modified, cfg)
        .map(|c| sha256_hex(c.data))
        .collect();
    let reused = mod_chunks
        .iter()
        .filter(|h| orig_hashes.contains(*h))
        .count();

    let reuse_ratio = reused as f64 / mod_chunks.len() as f64;
    assert!(
        reuse_ratio >= 0.85,
        "expected >=85% chunk reuse after 37-byte mid-file insertion, got {:.1}% ({reused}/{})",
        reuse_ratio * 100.0,
        mod_chunks.len()
    );
}

#[test]
fn streaming_chunk_reader_matches_slice_chunker_under_arbitrary_short_reads() {
    let cfg = ChunkingConfig::new(512, 2048, 8192).unwrap();
    let data = synthetic_bytes(96 * 1024 + 137, 0x1234_5678);

    let expected: Vec<(u64, String, Vec<u8>)> = chunk_slice(&data, cfg)
        .map(|c| (c.offset, sha256_hex(c.data), c.data.to_vec()))
        .collect();

    for step in [1usize, 7, 63, 513, 4099] {
        let mut streamed = Vec::new();
        let reader = ShortReader {
            inner: Cursor::new(&data),
            step,
        };
        let total = chunk_reader(reader, cfg, |chunk| {
            streamed.push((chunk.offset, chunk.id, chunk.data));
            Ok(())
        })
        .unwrap();
        assert_eq!(total, data.len() as u64);
        assert_eq!(streamed, expected, "mismatch for read step {step}");
    }
}

#[test]
fn edge_cases_empty_tiny_and_all_zero_inputs() {
    let cfg = ChunkingConfig::new(128, 512, 2048).unwrap();

    assert_eq!(chunk_slice(&[], cfg).count(), 0);
    let mut empty_seen = 0usize;
    let total = chunk_reader(Cursor::new(b"".as_slice()), cfg, |_| {
        empty_seen += 1;
        Ok(())
    })
    .unwrap();
    assert_eq!((total, empty_seen), (0, 0));

    let tiny = b"hello world";
    let chunks: Vec<_> = chunk_slice(tiny, cfg).collect();
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0].data, tiny);

    let zeros = vec![0u8; 5000];
    let zero_chunks: Vec<_> = chunk_slice(&zeros, cfg).collect();
    assert!(zero_chunks.iter().all(|c| c.data.len() <= cfg.max_size()));
    assert_eq!(
        zero_chunks.iter().map(|c| c.data.len()).sum::<usize>(),
        zeros.len()
    );
}

#[test]
fn chunk_manifest_v2_round_trips_computes_incremental_delta_and_reassembles() {
    let cfg = ChunkingConfig::new(512, 2048, 8192).unwrap();
    let base_blob = synthetic_bytes(64 * 1024, 0xABCD_0001);
    let mut edited_blob = base_blob.clone();
    edited_blob[10_000..10_016].copy_from_slice(&[0xFF; 16]);

    let mut store: HashMap<String, Vec<u8>> = HashMap::new();

    let mut m1 = ChunkManifestV2::new("2026-09-16T00:00:00Z", "1.0.0", None, cfg).unwrap();
    let mut m1_chunks = Vec::new();
    chunk_reader(Cursor::new(&base_blob), cfg, |chunk| {
        m1_chunks.push(ChunkDescriptor {
            id: chunk.id.clone(),
            length: chunk.data.len() as u32,
        });
        store.insert(chunk.id, chunk.data);
        Ok(())
    })
    .unwrap();
    m1.push_entry(ChunkedEntry {
        path: "db/lattice.db".to_string(),
        size: base_blob.len() as u64,
        mtime: Some(1_700_000_000),
        mode: Some(0o644),
        chunks: m1_chunks,
    })
    .unwrap();

    let encoded_m1 = m1.encode_zstd().unwrap();
    assert_eq!(&encoded_m1[..8], &MAGIC_V2);
    let decoded_m1 = ChunkManifestV2::decode_zstd(&encoded_m1).unwrap();
    assert_eq!(decoded_m1, m1);

    let known: HashSet<String> = decoded_m1
        .unique_chunk_ids()
        .into_iter()
        .map(str::to_owned)
        .collect();

    let mut m2 = ChunkManifestV2::new(
        "2026-09-16T01:00:00Z",
        "1.0.0",
        Some(sha256_hex(&encoded_m1)),
        cfg,
    )
    .unwrap();
    let mut m2_chunks = Vec::new();
    chunk_reader(Cursor::new(&edited_blob), cfg, |chunk| {
        m2_chunks.push(ChunkDescriptor {
            id: chunk.id.clone(),
            length: chunk.data.len() as u32,
        });
        store.insert(chunk.id, chunk.data);
        Ok(())
    })
    .unwrap();
    m2.push_entry(ChunkedEntry {
        path: "db/lattice.db".to_string(),
        size: edited_blob.len() as u64,
        mtime: Some(1_700_003_600),
        mode: Some(0o644),
        chunks: m2_chunks,
    })
    .unwrap();

    let missing = m2.missing_chunks(&known);
    assert!(
        !missing.is_empty() && missing.len() < m2.entries[0].chunks.len(),
        "incremental manifest should only upload changed chunks: {} missing of {}",
        missing.len(),
        m2.entries[0].chunks.len()
    );

    let mut rebuilt = Vec::new();
    let written = reassemble_entry(
        &m2.entries[0],
        |id| {
            store
                .get(id)
                .cloned()
                .ok_or_else(|| ArchiveError::Corrupt(format!("missing chunk {id}")))
        },
        &mut rebuilt,
    )
    .unwrap();
    assert_eq!(written, edited_blob.len() as u64);
    assert_eq!(rebuilt, edited_blob);

    // Tampered chunk bytes fail integrity verification during reassembly.
    let mut bad_out = Vec::new();
    let tampered = reassemble_entry(
        &m2.entries[0],
        |id| {
            let mut bytes = store.get(id).cloned().unwrap();
            bytes[0] ^= 0xFF;
            Ok(bytes)
        },
        &mut bad_out,
    );
    assert!(matches!(tampered, Err(ArchiveError::Corrupt(_))));
}

#[test]
fn manifest_validation_rejects_traversal_bad_magic_and_size_mismatch() {
    let cfg = ChunkingConfig::default();
    let mut m = ChunkManifestV2::new("2026-09-16T00:00:00Z", "1.0.0", None, cfg).unwrap();
    let err = m.push_entry(ChunkedEntry {
        path: "../escape.db".to_string(),
        size: 0,
        mtime: None,
        mode: None,
        chunks: Vec::new(),
    });
    assert!(matches!(err, Err(ArchiveError::Corrupt(_))));

    let bad_hash = m.push_entry(ChunkedEntry {
        path: "vault/note.md".to_string(),
        size: 10,
        mtime: None,
        mode: None,
        chunks: vec![ChunkDescriptor {
            id: "not-a-sha256".to_string(),
            length: 10,
        }],
    });
    assert!(matches!(bad_hash, Err(ArchiveError::Corrupt(_))));

    assert!(matches!(
        ChunkManifestV2::decode_zstd(b"LATTBKP\x01xxxx"),
        Err(ArchiveError::Corrupt(_))
    ));
    assert!(matches!(
        ChunkManifestV2::decode_zstd(b"SRCWBKP\x03xxxx"),
        Err(ArchiveError::UnsupportedVersion(3))
    ));
}

#[test]
fn config_and_manifest_reject_invalid_bounds_duplicates_bad_parent_and_noncanonical_paths() {
    assert!(ChunkingConfig::new(0, 0, 0).is_err());
    assert!(ChunkingConfig::new(64, 32, 128).is_err());
    assert!(ChunkingConfig::new(64, 256, 128).is_err());
    assert!(ChunkingConfig::new(64, 128, MAX_ALLOWED_CHUNK_SIZE + 1).is_err());

    let cfg = ChunkingConfig::default();
    assert!(matches!(
        ChunkManifestV2::new(
            "2026-09-16T00:00:00Z",
            "1.0.0",
            Some("not-a-valid-sha256".to_string()),
            cfg,
        ),
        Err(ArchiveError::Corrupt(_))
    ));

    let mut m = ChunkManifestV2::new("2026-09-16T00:00:00Z", "1.0.0", None, cfg).unwrap();
    for bad_path in ["a/b/", "a//b", "a\0b", "./a.md", "a/./b.md", "/abs.md"] {
        let res = m.push_entry(ChunkedEntry {
            path: bad_path.to_string(),
            size: 0,
            mtime: None,
            mode: None,
            chunks: Vec::new(),
        });
        assert!(
            matches!(res, Err(ArchiveError::Corrupt(_))),
            "expected rejection for path '{bad_path}'"
        );
    }

    let valid_entry = ChunkedEntry {
        path: "vault/note.md".to_string(),
        size: 0,
        mtime: None,
        mode: None,
        chunks: Vec::new(),
    };
    m.push_entry(valid_entry.clone()).unwrap();
    assert!(matches!(
        m.push_entry(valid_entry.clone()),
        Err(ArchiveError::Corrupt(_))
    ));

    // Also caught by `validate()` on a deserialized manifest with duplicates or bad parent.
    m.entries.push(valid_entry);
    assert!(matches!(m.validate(), Err(ArchiveError::Corrupt(_))));
    m.entries.pop();
    m.parent_manifest_id = Some("bad-parent".to_string());
    assert!(matches!(m.validate(), Err(ArchiveError::Corrupt(_))));
}
