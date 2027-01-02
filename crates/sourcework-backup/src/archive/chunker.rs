//! Content-defined chunking (pure-Rust Gear-hash FastCDC) and incremental
//! chunk manifest codec foundation for backup format v2 (`SRCWBKP\x02`).
//!
//! V1 archives (`LATTBKP\x01`) remain the active full-snapshot wire format and
//! stay 100% readable and writable; this module provides the deterministic
//! chunking, content addressing, manifest encoding, incremental diffing, and
//! integrity-checked reassembly primitives for v2 incremental chunk packs.

use std::collections::HashSet;
use std::io::{self, Cursor, Read, Write};
use std::path::{Component, Path};

use serde::{Deserialize, Serialize};
use sourcework_core::shared::hash::sha256_hex;

use super::format::ArchiveError;

/// File magic for future v2 incremental chunk-pack manifests.
/// Distinct from v1's `LATTBKP\x01` so v1 and v2 readers never collide.
pub const MAGIC_V2: [u8; 8] = *b"SRCWBKP\x02";

/// Format version tag for v2 chunk manifests.
pub const FORMAT_VERSION_V2: u8 = 2;

/// Minimum physical chunk size default (16 KiB).
///
/// Physical chunk-pack sizing bound: chunks smaller than 16 KiB inflate
/// manifest and per-chunk AEAD header overhead relative to payload bytes.
pub const DEFAULT_MIN_CHUNK_SIZE: usize = 16 * 1024;

/// Target average physical chunk size default (64 KiB).
///
/// Physical chunk-pack sizing bound: balances deduplication granularity across
/// edited SQLite pages and markdown notes against chunk-index cardinality.
pub const DEFAULT_AVG_CHUNK_SIZE: usize = 64 * 1024;

/// Maximum physical chunk size default (256 KiB).
///
/// Physical chunk-pack sizing bound: bounds per-chunk streaming buffer memory
/// and prevents incompressible/zero-filled runs from defeating deduplication.
pub const DEFAULT_MAX_CHUNK_SIZE: usize = 256 * 1024;

/// Lowest configurable chunk minimum (64 bytes, matching the 64-byte Gear
/// rolling-hash synchronization window).
pub const MIN_ALLOWED_CHUNK_SIZE: usize = 64;

/// Upper physical buffer guard for a single chunk (16 MiB) so streaming
/// chunking and manifest decoding stay bounded in RAM.
pub const MAX_ALLOWED_CHUNK_SIZE: usize = 16 * 1024 * 1024;

/// Upper decompression guard when decoding a compressed v2 manifest (64 MiB),
/// preventing zip-bomb OOM on untrusted archive metadata.
const MAX_DECODED_MANIFEST_BYTES: usize = 64 * 1024 * 1024;

/// zstd compression level used for v2 chunk manifests.
const MANIFEST_ZSTD_LEVEL: i32 = 3;

/// FastCDC normalization shift (NC-2): stricter mask below `avg_size`, looser
/// mask above `avg_size`, tightening chunk-size variance around `avg_size`.
const NORMALIZATION_LEVEL: u32 = 2;

/// Deterministic 256-entry 64-bit Gear hash table (SplitMix64 seeded with
/// `0x243f_6a88_85a3_08d3`). Fixed across platforms so chunk boundaries are
/// byte-for-byte reproducible across machines and releases.
const GEAR_TABLE: [u64; 256] = [
    0x2cb0_f69f_4abe_a221,
    0x9417_0347_2314_8989,
    0xdd55_5950_609d_fe03,
    0xdbaf_b150_deb1_2800,
    0x7e78_9b2e_6c44_2cb6,
    0xf41e_5636_c7e4_f8c4,
    0x0959_d150_f8fb_a7e4,
    0xa973_16f1_3cdb_9eea,
    0x74cd_8258_f952_0068,
    0x55c7_4a62_e116_868b,
    0xd2f4_c799_a202_3cbd,
    0xdf98_cb79_a37b_51b9,
    0x396f_5885_524f_3905,
    0xaf1d_5638_6ca3_b276,
    0xa9ff_be6b_5104_e85a,
    0x6bd0_c51b_9fd5_33b3,
    0x980c_e91c_50ab_4b56,
    0x28ac_3957_80fe_62c5,
    0x7689_12e3_a6bc_edc7,
    0x50b3_e8c9_332c_7c88,
    0xce3b_bfe5_20bd_47da,
    0xcba6_c8e8_e0bb_7c4f,
    0xbf19_4db8_434a_346d,
    0x7d8f_2a7b_6041_6d7f,
    0x0849_d1f6_e0e1_0a5e,
    0x7654_b590_d064_e22f,
    0x16d1_da95_07df_3af2,
    0xf63a_ef10_89ea_30e4,
    0x9ade_6673_cc6c_522b,
    0x4c75_bc27_4e37_087c,
    0xd35e_12b4_9f51_f27b,
    0x22dd_f2ff_cee4_81ea,
    0x0600_7fb1_3c59_a1f1,
    0x8966_a38c_651e_a4da,
    0x2524_2f01_8fc0_1ac6,
    0xa73e_c74f_a31b_717c,
    0x7ee0_abdd_9797_d3a2,
    0x5c06_ff7d_c4ac_1880,
    0x8434_e410_42c2_8a7d,
    0x770a_372d_6432_7351,
    0xeed9_40da_d9e9_c06d,
    0x8977_e936_4652_4825,
    0xa989_7f0a_62a5_1616,
    0xa35d_4250_c53f_2b3a,
    0x4072_542a_94b9_c33e,
    0x3154_a7a6_2447_e8ab,
    0x6868_6571_2a1a_245e,
    0x0fba_6772_7d7b_3b98,
    0x0634_e202_4536_912f,
    0xd9ff_52a2_6cf9_881a,
    0x9435_dc03_99f9_32da,
    0x18d3_9fc1_af93_e7f0,
    0x12f7_147c_1e7f_46ab,
    0xdedf_6678_3edd_b4a0,
    0x6f75_4806_1455_4798,
    0xe40e_95e8_ef84_bde2,
    0xbb41_fe60_1fef_b566,
    0x5c37_02e4_c7bf_19f1,
    0x8c7d_1d0d_3d4a_8ec5,
    0xee77_9996_ba62_dccb,
    0x80cc_b15b_f530_844b,
    0xdf56_e7dc_4d57_959c,
    0x9eb8_6a81_fe90_b68e,
    0x6a25_741f_a696_fbd3,
    0x7009_3463_85a4_5644,
    0x8f4a_cc8c_1520_dd73,
    0x75a5_9d61_ae0f_8464,
    0xd960_0a5f_4b8b_735c,
    0x90ee_70d4_c277_4058,
    0x8a5f_6c4b_9a61_3341,
    0xbae9_4e09_7390_fd42,
    0x6537_2770_8a8c_ae7c,
    0x54a6_4593_163b_976f,
    0x551f_b926_1926_a565,
    0x903b_2aad_4c38_672a,
    0x8373_1d92_9aa1_ff24,
    0x4831_1d2e_c01f_36ed,
    0x53a5_db5b_92e3_13ef,
    0xd3b8_cb60_8aab_8b70,
    0x0f02_2cd0_22ea_0cbf,
    0xba7e_97a1_2f21_baa6,
    0xb895_acc1_e36f_3046,
    0x88cb_4b1a_dbf0_f0c0,
    0xa08f_47ed_d89b_430b,
    0x4060_ccb3_6efd_6c18,
    0x0dcf_835f_b6b9_345e,
    0x38df_4ac4_6ee5_762b,
    0x9863_6035_7932_dcbd,
    0xbdeb_8d63_741f_e7d9,
    0x5d23_cb0a_edff_c430,
    0x6a5e_fe3a_8421_00a4,
    0x0d4c_c01b_f4e0_9a16,
    0x03db_ef42_17c9_7212,
    0x3d8d_ed6c_69c8_b3ac,
    0x53d2_90fa_4dce_e280,
    0x00ce_7064_7800_0997,
    0xbdf7_b12c_5675_6763,
    0x06c9_9071_719d_c103,
    0xd589_7678_e0df_3fee,
    0x7442_9d9a_c72f_7146,
    0x9730_ae76_9149_cbba,
    0x10ec_1a63_6fd6_612d,
    0x5dc5_d9ea_650f_a766,
    0xb360_e068_cac3_adc2,
    0xf8df_11cb_5ce1_7a0c,
    0xa929_2bba_e219_1df9,
    0x3f3d_1691_57da_4aef,
    0x41d2_dab3_3367_f9df,
    0x95e6_71ee_fbd3_3cae,
    0xd5be_dcac_b64a_8fa9,
    0xe494_760f_1ba4_5656,
    0x21b5_56b8_b6ee_2c5f,
    0xa1ed_31d3_d69b_05cc,
    0x0258_19f9_71a3_9e83,
    0xb9b3_379a_4081_919a,
    0x5507_5864_0bf1_4a28,
    0x151f_eebb_4e04_0f10,
    0x4234_90df_7adf_c8b3,
    0x8bae_8d6e_276c_88e4,
    0x526d_d4f7_2081_1612,
    0xffd5_fb93_b0b2_d28c,
    0xa9ab_b68f_8302_15a8,
    0x1751_110c_78d0_39fe,
    0x103f_09c7_6e08_c0b5,
    0x2862_583c_e905_324f,
    0x9398_2975_1e94_5862,
    0xfd2b_af95_4395_47ee,
    0x3f96_e3e8_8a7e_3ef0,
    0x3db3_4783_d40d_6e72,
    0xb2fd_49e4_1fa2_5861,
    0x18d2_c928_bf0b_c4a3,
    0x2806_ff0a_63ce_82b4,
    0x8674_8de3_e144_04e4,
    0xa22a_e3b5_ff1a_68ce,
    0x3162_14df_224e_0d71,
    0xd8fb_60f9_bcdd_e6b5,
    0x7593_1e90_d5b6_88cd,
    0x9797_4eee_0cea_70ba,
    0x3c0e_3e31_c228_6c53,
    0x538b_c977_baa5_c994,
    0xf384_a290_8191_bd29,
    0x0e28_d068_38b5_55d6,
    0xe3cf_2205_411e_6d7a,
    0xedec_b325_806e_77f0,
    0x5b84_63e7_456b_20b8,
    0x5569_ba97_1a13_cabd,
    0x97d3_d2e3_44f1_e484,
    0x1770_4ebf_a549_1f08,
    0xd068_9687_95a3_2b72,
    0x7d57_9c7c_04ae_a72a,
    0x056f_6c5d_6e07_d38d,
    0x8267_cc6e_c506_9efc,
    0xdf27_0c1e_f218_52df,
    0x75f3_cfa3_ff5b_74a8,
    0x9453_cd41_c909_3294,
    0xad8c_c50d_0215_8220,
    0x494a_8e68_b681_1522,
    0xfdc2_dc1f_b526_a978,
    0xa00d_7fb4_7afa_2772,
    0x02a5_a6b2_2b45_d376,
    0xdb7a_3206_86bd_2cbb,
    0xbb7e_c9db_8ed8_4107,
    0xa041_9a50_6cb5_35ef,
    0x7516_78b4_c82d_1e2a,
    0xd6a0_398c_a01e_f5ac,
    0xbec9_d0e6_fd0b_27e8,
    0x363e_d5d9_97c5_10ea,
    0xaa8c_fd10_1861_575f,
    0xc35f_6c57_190c_3646,
    0xaa58_edd1_230b_6282,
    0xaee6_bb4c_9950_9c3a,
    0x6a1e_8c62_db7b_532b,
    0xd275_c05e_4924_350a,
    0xdd5c_0daa_5d4b_823e,
    0xa9ae_1099_9c1f_45da,
    0xd077_8e07_6a84_6e20,
    0x6f73_04ae_cd9b_bf45,
    0x692a_b383_113c_68ae,
    0x8b02_8035_6f48_4328,
    0x9986_6efb_37b7_2076,
    0xb579_7760_c710_8ba6,
    0x439f_ebc3_3d5c_0ca0,
    0xa306_a36c_73e8_1d09,
    0xa927_b037_250b_c6b9,
    0xdf2b_de70_9a68_740b,
    0xedcd_7067_20f9_32cc,
    0x61a8_84c3_01ee_6d4e,
    0x8108_0842_90f3_f2ef,
    0x2832_1ea1_1485_bd62,
    0x969e_36e0_e6f9_b6de,
    0x3e6b_1d5c_f28c_5483,
    0xc72e_bc00_7007_6b77,
    0x13d7_3121_a7a4_48f6,
    0x2274_3fa7_95fe_b53a,
    0x2bd6_08cc_a780_3150,
    0xcae4_b572_3d21_581c,
    0x8e70_bbb8_7a85_a239,
    0xd980_23b8_73b1_29ae,
    0x77b6_9e4f_cfe5_3920,
    0x0508_e387_973f_9b5f,
    0xbf29_66d2_83c6_4f11,
    0xaecd_f570_19e2_3471,
    0x36e7_a8e9_98fe_1e04,
    0x0780_542b_b39c_8cd9,
    0x4095_e66d_ab7a_ee65,
    0x2086_7042_01a7_469e,
    0x5a5d_6984_42d2_e216,
    0xe421_1067_3948_5e0c,
    0xea88_e48d_6eed_d5ed,
    0xf8f9_1dad_5142_564d,
    0x0504_199b_2e70_f466,
    0xa0b0_e2c6_526d_6ee5,
    0xfb3b_ef18_a0e0_c8a9,
    0x197b_1a52_36d9_566b,
    0xb14e_3945_730a_5bdf,
    0xb9b7_d690_6877_ea75,
    0xf618_a46b_8de6_1fc1,
    0x3fb8_8949_7a2f_1241,
    0xb3ae_eaf7_fefa_8bc5,
    0xcbe1_00a2_efd6_3f9a,
    0x3556_1525_43cc_4204,
    0xd960_5d47_0d63_ab58,
    0x1554_5749_b38b_81b5,
    0x22db_5baa_269e_9752,
    0x7800_40e3_0aa2_c9e6,
    0xc180_448b_0640_c9cb,
    0x6b2a_4924_83c9_456e,
    0xa76c_ee29_e128_036c,
    0x089f_699d_6bb0_f074,
    0x29fa_f344_4484_6eca,
    0xb3c9_8202_3f05_a58b,
    0xe6ef_c665_81e0_3a5a,
    0x5293_9eb6_4b75_8485,
    0xf935_4e3d_f005_a534,
    0xc68b_2a01_2aa9_9d70,
    0xea7d_677d_c139_7e0f,
    0x1734_bd4c_86de_6e03,
    0x0356_a824_5938_8a9f,
    0xc43a_a3ec_e426_6ee2,
    0x893b_c7d1_412e_ae2d,
    0x3aab_4974_4f9b_080e,
    0xed29_4b9d_fc77_6923,
    0xcd6e_499b_5d4d_ade2,
    0x9550_e1f6_c3b3_6609,
    0x2283_c0a2_7f96_4ef1,
    0x3a97_6091_9b27_6c63,
    0xdec8_b250_69a7_0cfb,
    0x3b5f_ab43_05a8_19c8,
    0x37ac_cf03_3fb2_6034,
    0x9c01_f1c5_2e85_78dd,
    0xc810_f467_6d87_01df,
    0x6233_712c_854b_1dfc,
    0x90fa_9224_6448_45d6,
    0x9305_a3af_e347_f3d0,
    0xd5e6_6dbd_1941_872b,
    0xe23f_a3d2_ba84_472e,
];

/// FastCDC chunk sizing parameters, valid by construction.
///
/// Fields are private so every instance satisfies
/// `MIN_ALLOWED_CHUNK_SIZE <= min_size <= avg_size <= max_size <= MAX_ALLOWED_CHUNK_SIZE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkingConfig {
    min_size: usize,
    avg_size: usize,
    max_size: usize,
}

impl Default for ChunkingConfig {
    fn default() -> Self {
        Self {
            min_size: DEFAULT_MIN_CHUNK_SIZE,
            avg_size: DEFAULT_AVG_CHUNK_SIZE,
            max_size: DEFAULT_MAX_CHUNK_SIZE,
        }
    }
}

impl ChunkingConfig {
    /// Validate and build a chunking configuration.
    pub fn new(min_size: usize, avg_size: usize, max_size: usize) -> Result<Self, ArchiveError> {
        if min_size < MIN_ALLOWED_CHUNK_SIZE {
            return Err(ArchiveError::Other(format!(
                "min_size {min_size} must be at least {MIN_ALLOWED_CHUNK_SIZE}"
            )));
        }
        if avg_size < min_size || max_size < avg_size {
            return Err(ArchiveError::Other(format!(
                "chunk sizes must satisfy min ({min_size}) <= avg ({avg_size}) <= max ({max_size})"
            )));
        }
        if max_size > MAX_ALLOWED_CHUNK_SIZE {
            return Err(ArchiveError::Other(format!(
                "max_size {max_size} exceeds physical buffer bound {MAX_ALLOWED_CHUNK_SIZE}"
            )));
        }
        Ok(Self {
            min_size,
            avg_size,
            max_size,
        })
    }

    pub const fn min_size(self) -> usize {
        self.min_size
    }

    pub const fn avg_size(self) -> usize {
        self.avg_size
    }

    pub const fn max_size(self) -> usize {
        self.max_size
    }

    fn masks(self) -> (u64, u64) {
        let avg_bits = self
            .avg_size
            .next_power_of_two()
            .trailing_zeros()
            .clamp(6, 24);
        let small_bits = avg_bits.saturating_add(NORMALIZATION_LEVEL).min(48);
        let large_bits = avg_bits.saturating_sub(NORMALIZATION_LEVEL).max(4);
        (high_bit_mask(small_bits), high_bit_mask(large_bits))
    }
}

/// Mask selecting the top `bits` of the 64-bit Gear fingerprint. Because each
/// Gear step shifts left by 1, the high bits depend on a full 64-byte context
/// window and synchronize identically across streams within 64 bytes of an edit.
const fn high_bit_mask(bits: u32) -> u64 {
    if bits >= 64 {
        u64::MAX
    } else if bits == 0 {
        0
    } else {
        u64::MAX << (64 - bits)
    }
}

#[inline]
fn gear_value(byte: u8) -> u64 {
    GEAR_TABLE.get(usize::from(byte)).copied().unwrap_or(0)
}

/// Find the length of the next FastCDC chunk starting at index 0 of `data`.
pub fn next_chunk_len(data: &[u8], config: ChunkingConfig) -> usize {
    let len = data.len();
    if len <= config.min_size {
        return len;
    }

    let max_pos = len.min(config.max_size);
    let normal_pos = max_pos.min(config.avg_size);
    let (mask_small, mask_large) = config.masks();

    // Seed the Gear state across the 64 bytes leading into `min_size` so cut
    // decisions at `min_size` already see a full 64-byte rolling window.
    let warmup_start = config.min_size.saturating_sub(64);
    let mut fp = 0u64;
    if let Some(warmup) = data.get(warmup_start..config.min_size) {
        for &byte in warmup {
            fp = (fp << 1).wrapping_add(gear_value(byte));
        }
    }

    if let Some(first_zone) = data.get(config.min_size..normal_pos) {
        for (offset, &byte) in first_zone.iter().enumerate() {
            fp = (fp << 1).wrapping_add(gear_value(byte));
            if (fp & mask_small) == 0 {
                return config.min_size.saturating_add(offset).saturating_add(1);
            }
        }
    }

    if let Some(second_zone) = data.get(normal_pos..max_pos) {
        for (offset, &byte) in second_zone.iter().enumerate() {
            fp = (fp << 1).wrapping_add(gear_value(byte));
            if (fp & mask_large) == 0 {
                return normal_pos.saturating_add(offset).saturating_add(1);
            }
        }
    }

    max_pos
}

/// Borrowed slice of one content-defined chunk from an in-memory buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkRef<'a> {
    pub offset: u64,
    pub data: &'a [u8],
}

/// Owned content-defined chunk emitted by [`chunk_reader`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub offset: u64,
    pub id: String,
    pub data: Vec<u8>,
}

/// Zero-copy iterator splitting a slice into deterministic FastCDC chunks.
pub struct ChunkIter<'a> {
    remaining: &'a [u8],
    offset: u64,
    config: ChunkingConfig,
}

impl<'a> Iterator for ChunkIter<'a> {
    type Item = ChunkRef<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.remaining.is_empty() {
            return None;
        }
        let cut = next_chunk_len(self.remaining, self.config);
        if cut == 0 {
            return None;
        }
        let (head, tail) = self.remaining.split_at_checked(cut)?;
        let offset = self.offset;
        self.offset = self.offset.saturating_add(head.len() as u64);
        self.remaining = tail;
        Some(ChunkRef { offset, data: head })
    }
}

/// Iterate deterministic FastCDC chunks over an in-memory slice.
pub fn chunk_slice(data: &[u8], config: ChunkingConfig) -> ChunkIter<'_> {
    ChunkIter {
        remaining: data,
        offset: 0,
        config,
    }
}

/// Stream deterministic FastCDC chunks from any [`Read`] in `O(max_size)` RAM.
///
/// Produces byte-for-byte identical chunk boundaries and SHA-256 IDs to
/// [`chunk_slice`] regardless of the underlying reader's short-read sizes.
/// Returns the total plaintext bytes consumed.
pub fn chunk_reader<R: Read>(
    mut reader: R,
    config: ChunkingConfig,
    mut on_chunk: impl FnMut(Chunk) -> Result<(), ArchiveError>,
) -> Result<u64, ArchiveError> {
    let valid = ChunkingConfig::new(config.min_size, config.avg_size, config.max_size)?;
    let mut buffer = Vec::with_capacity(valid.max_size);
    let mut read_scratch = vec![0u8; valid.max_size.min(64 * 1024)];
    let mut offset = 0u64;
    let mut eof = false;

    loop {
        while !eof && buffer.len() < valid.max_size {
            let need = valid
                .max_size
                .saturating_sub(buffer.len())
                .min(read_scratch.len());
            let Some(slot) = read_scratch.get_mut(..need) else {
                break;
            };
            match reader.read(slot) {
                Ok(0) => eof = true,
                Ok(n) => {
                    if let Some(read_bytes) = slot.get(..n) {
                        buffer.extend_from_slice(read_bytes);
                    }
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) => return Err(ArchiveError::Io(err)),
            }
        }

        if buffer.is_empty() {
            return Ok(offset);
        }

        let cut = next_chunk_len(&buffer, valid).min(buffer.len());
        let chunk_bytes: Vec<u8> = buffer.drain(..cut).collect();
        let id = sha256_hex(&chunk_bytes);
        let chunk_len = chunk_bytes.len() as u64;
        on_chunk(Chunk {
            offset,
            id,
            data: chunk_bytes,
        })?;
        offset = offset.saturating_add(chunk_len);
    }
}

/// Content-addressed reference to one chunk inside a v2 manifest.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChunkDescriptor {
    /// Lowercase 64-character SHA-256 hex digest of the plaintext chunk bytes.
    pub id: String,
    /// Plaintext byte length of this chunk.
    pub length: u32,
}

/// One file entry described as an ordered list of content-defined chunks.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChunkedEntry {
    /// Portable forward-slashed relative archive path.
    pub path: String,
    /// Total plaintext file size in bytes (must equal the sum of `chunks[*].length`).
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mtime: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<u32>,
    pub chunks: Vec<ChunkDescriptor>,
}

/// Incremental backup manifest foundation (format version 2).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChunkManifestV2 {
    pub version: u8,
    pub created_at: String,
    pub app_version: String,
    /// Optional content digest of the previous manifest this snapshot builds on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_manifest_id: Option<String>,
    pub min_chunk_size: u32,
    pub avg_chunk_size: u32,
    pub max_chunk_size: u32,
    pub entries: Vec<ChunkedEntry>,
    pub total_plaintext_bytes: u64,
}

impl ChunkManifestV2 {
    /// Create a new v2 manifest with validated chunking parameters.
    pub fn new(
        created_at: impl Into<String>,
        app_version: impl Into<String>,
        parent_manifest_id: Option<String>,
        config: ChunkingConfig,
    ) -> Result<Self, ArchiveError> {
        let valid = ChunkingConfig::new(config.min_size, config.avg_size, config.max_size)?;
        if let Some(ref parent_id) = parent_manifest_id {
            if !is_valid_sha256_hex(parent_id) {
                return Err(ArchiveError::Corrupt(format!(
                    "invalid parent_manifest_id digest '{parent_id}'"
                )));
            }
        }
        Ok(Self {
            version: FORMAT_VERSION_V2,
            created_at: created_at.into(),
            app_version: app_version.into(),
            parent_manifest_id,
            min_chunk_size: u32::try_from(valid.min_size)
                .map_err(|_| ArchiveError::Other("min_chunk_size overflow".to_string()))?,
            avg_chunk_size: u32::try_from(valid.avg_size)
                .map_err(|_| ArchiveError::Other("avg_chunk_size overflow".to_string()))?,
            max_chunk_size: u32::try_from(valid.max_size)
                .map_err(|_| ArchiveError::Other("max_chunk_size overflow".to_string()))?,
            entries: Vec::new(),
            total_plaintext_bytes: 0,
        })
    }

    /// Add a chunked file entry and update `total_plaintext_bytes`.
    pub fn push_entry(&mut self, entry: ChunkedEntry) -> Result<(), ArchiveError> {
        validate_entry(&entry, self.max_chunk_size)?;
        if self
            .entries
            .iter()
            .any(|existing| existing.path == entry.path)
        {
            return Err(ArchiveError::Corrupt(format!(
                "duplicate chunk manifest entry path '{}'",
                entry.path
            )));
        }
        self.total_plaintext_bytes = self
            .total_plaintext_bytes
            .checked_add(entry.size)
            .ok_or_else(|| ArchiveError::Corrupt("manifest byte total overflow".to_string()))?;
        self.entries.push(entry);
        Ok(())
    }

    /// Validate structural invariants, chunk digests, sizing bounds, and safe paths.
    pub fn validate(&self) -> Result<(), ArchiveError> {
        if self.version != FORMAT_VERSION_V2 {
            return Err(ArchiveError::UnsupportedVersion(self.version));
        }
        if let Some(ref parent_id) = self.parent_manifest_id {
            if !is_valid_sha256_hex(parent_id) {
                return Err(ArchiveError::Corrupt(format!(
                    "invalid parent_manifest_id digest '{parent_id}'"
                )));
            }
        }
        let _ = ChunkingConfig::new(
            self.min_chunk_size as usize,
            self.avg_chunk_size as usize,
            self.max_chunk_size as usize,
        )?;
        let mut seen_paths = HashSet::with_capacity(self.entries.len());
        let mut total = 0u64;
        for entry in &self.entries {
            validate_entry(entry, self.max_chunk_size)?;
            if !seen_paths.insert(entry.path.as_str()) {
                return Err(ArchiveError::Corrupt(format!(
                    "duplicate chunk manifest entry path '{}'",
                    entry.path
                )));
            }
            total = total
                .checked_add(entry.size)
                .ok_or_else(|| ArchiveError::Corrupt("manifest byte total overflow".to_string()))?;
        }
        if total != self.total_plaintext_bytes {
            return Err(ArchiveError::Corrupt(format!(
                "manifest total_plaintext_bytes {} does not match entry sum {total}",
                self.total_plaintext_bytes
            )));
        }
        Ok(())
    }

    /// Encode this manifest as `MAGIC_V2 || zstd(json)`.
    pub fn encode_zstd(&self) -> Result<Vec<u8>, ArchiveError> {
        self.validate()?;
        let json = serde_json::to_vec(self)?;
        let mut out = Vec::with_capacity(MAGIC_V2.len() + json.len() / 2);
        out.extend_from_slice(&MAGIC_V2);
        let mut encoder = zstd::Encoder::new(out, MANIFEST_ZSTD_LEVEL)?;
        encoder.write_all(&json)?;
        Ok(encoder.finish()?)
    }

    /// Decode and validate a `MAGIC_V2 || zstd(json)` manifest payload.
    pub fn decode_zstd(bytes: &[u8]) -> Result<Self, ArchiveError> {
        let Some(magic) = bytes.get(..MAGIC_V2.len()) else {
            return Err(ArchiveError::Corrupt(
                "v2 chunk manifest is truncated".to_string(),
            ));
        };
        if magic.get(..7) != MAGIC_V2.get(..7) {
            return Err(ArchiveError::Corrupt(
                "not a Sourcework v2 chunk manifest".to_string(),
            ));
        }
        let version = magic.get(7).copied().unwrap_or(0);
        if version != FORMAT_VERSION_V2 {
            return Err(ArchiveError::UnsupportedVersion(version));
        }
        let payload = bytes.get(MAGIC_V2.len()..).unwrap_or(&[]);
        let decoder = zstd::Decoder::new(Cursor::new(payload))?;
        let mut limited = decoder.take((MAX_DECODED_MANIFEST_BYTES as u64).saturating_add(1));
        let mut decoded = Vec::new();
        limited.read_to_end(&mut decoded)?;
        if decoded.len() > MAX_DECODED_MANIFEST_BYTES {
            return Err(ArchiveError::Corrupt(format!(
                "v2 chunk manifest exceeds maximum decoded size of {MAX_DECODED_MANIFEST_BYTES} bytes"
            )));
        }
        let manifest: Self = serde_json::from_slice(&decoded)?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// Distinct chunk digests referenced across all entries in this manifest.
    pub fn unique_chunk_ids(&self) -> HashSet<&str> {
        self.entries
            .iter()
            .flat_map(|entry| entry.chunks.iter().map(|c| c.id.as_str()))
            .collect()
    }

    /// Deduplicated descriptors for chunks absent from `known_chunks`, preserving
    /// deterministic first-seen order for incremental pack writing.
    pub fn missing_chunks<'a>(
        &'a self,
        known_chunks: &HashSet<String>,
    ) -> Vec<&'a ChunkDescriptor> {
        let mut scheduled = HashSet::new();
        let mut missing = Vec::new();
        for entry in &self.entries {
            for chunk in &entry.chunks {
                if !known_chunks.contains(&chunk.id) && scheduled.insert(chunk.id.as_str()) {
                    missing.push(chunk);
                }
            }
        }
        missing
    }
}

/// Reassemble `entry` by fetching each referenced chunk, verifying both byte
/// length and SHA-256 digest before writing to `out`.
pub fn reassemble_entry<W, F>(
    entry: &ChunkedEntry,
    mut fetch_chunk: F,
    out: &mut W,
) -> Result<u64, ArchiveError>
where
    W: Write,
    F: FnMut(&str) -> Result<Vec<u8>, ArchiveError>,
{
    let mut written = 0u64;
    for desc in &entry.chunks {
        let bytes = fetch_chunk(&desc.id)?;
        if bytes.len() != desc.length as usize {
            return Err(ArchiveError::Corrupt(format!(
                "chunk {} length mismatch: expected {}, got {}",
                desc.id,
                desc.length,
                bytes.len()
            )));
        }
        let actual = sha256_hex(&bytes);
        if actual != desc.id {
            return Err(ArchiveError::Corrupt(format!(
                "chunk {} digest mismatch (computed {actual})",
                desc.id
            )));
        }
        out.write_all(&bytes)?;
        written = written.saturating_add(bytes.len() as u64);
    }
    if written != entry.size {
        return Err(ArchiveError::Corrupt(format!(
            "entry {} reassembled size {written} does not match manifest size {}",
            entry.path, entry.size
        )));
    }
    Ok(written)
}

fn validate_entry(entry: &ChunkedEntry, max_chunk_size: u32) -> Result<(), ArchiveError> {
    validate_entry_path(&entry.path)?;
    let mut sum = 0u64;
    for chunk in &entry.chunks {
        if !is_valid_sha256_hex(&chunk.id) {
            return Err(ArchiveError::Corrupt(format!(
                "invalid chunk digest '{}'",
                chunk.id
            )));
        }
        if chunk.length == 0 || chunk.length > max_chunk_size {
            return Err(ArchiveError::Corrupt(format!(
                "chunk {} length {} outside 1..={max_chunk_size}",
                chunk.id, chunk.length
            )));
        }
        sum = sum
            .checked_add(u64::from(chunk.length))
            .ok_or_else(|| ArchiveError::Corrupt("entry chunk length overflow".to_string()))?;
    }
    if sum != entry.size {
        return Err(ArchiveError::Corrupt(format!(
            "entry '{}' declared size {} does not match chunk sum {sum}",
            entry.path, entry.size
        )));
    }
    Ok(())
}

fn validate_entry_path(raw: &str) -> Result<(), ArchiveError> {
    if raw.is_empty()
        || raw.contains('\0')
        || raw.contains('\\')
        || raw.starts_with('/')
        || raw.ends_with('/')
        || raw.contains("//")
    {
        return Err(ArchiveError::Corrupt(format!(
            "unsafe chunk manifest entry path '{raw}'"
        )));
    }
    let mut parts = Vec::new();
    for component in Path::new(raw).components() {
        match component {
            Component::Normal(part) => {
                let Some(segment) = part.to_str() else {
                    return Err(ArchiveError::Corrupt(format!(
                        "non-UTF-8 chunk manifest entry path '{raw}'"
                    )));
                };
                parts.push(segment);
            }
            _ => {
                return Err(ArchiveError::Corrupt(format!(
                    "unsafe chunk manifest entry path '{raw}'"
                )));
            }
        }
    }
    if parts.is_empty() || parts.join("/") != raw {
        return Err(ArchiveError::Corrupt(format!(
            "non-canonical chunk manifest entry path '{raw}'"
        )));
    }
    Ok(())
}

fn is_valid_sha256_hex(raw: &str) -> bool {
    raw.len() == 64 && raw.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests;
