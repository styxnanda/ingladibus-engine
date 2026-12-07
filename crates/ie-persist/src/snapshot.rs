//! Snapshot files: a fixed header followed by `zstd(postcard(WorldSnapshot))`.
//!
//! ```text
//! magic "IESAVE\0\1" (8) | format u32 | content hash (32) | state hash (32) | now u64 | seed u64
//! ```
//! All integers are little-endian. The state hash is BLAKE3 over the uncompressed postcard bytes,
//! which equals `Simulation::state_hash`.

use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;

use ie_content::ContentDb;
use ie_sim::{Simulation, WorldSnapshot};
use ie_types::SimTime;

use crate::PersistError;

const MAGIC: [u8; 8] = *b"IESAVE\0\x01";
/// Bumped on every incompatible change of the snapshot layout.
pub const FORMAT_VERSION: u32 = 1;
const HEADER_LEN: usize = 8 + 4 + 32 + 32 + 8 + 8;
/// Largest save file we will read.
const MAX_FILE_BYTES: u64 = 512 * 1024 * 1024;
/// Largest world we will decompress.
const MAX_WORLD_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// The fixed-size front of a save file.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct SnapshotHeader {
    /// Format version.
    pub format: u32,
    /// Hash of the content packs the world was built with.
    pub content_hash: [u8; 32],
    /// Hash of the world state.
    pub state_hash: [u8; 32],
    /// Simulation time of the snapshot.
    pub now: SimTime,
    /// Root seed.
    pub seed: u64,
}

fn encode_header(h: &SnapshotHeader) -> Vec<u8> {
    let mut v = Vec::with_capacity(HEADER_LEN);
    v.extend_from_slice(&MAGIC);
    v.extend_from_slice(&h.format.to_le_bytes());
    v.extend_from_slice(&h.content_hash);
    v.extend_from_slice(&h.state_hash);
    v.extend_from_slice(&h.now.0.to_le_bytes());
    v.extend_from_slice(&h.seed.to_le_bytes());
    v
}

fn decode_header(bytes: &[u8]) -> Result<SnapshotHeader, PersistError> {
    if bytes.len() < HEADER_LEN || bytes[..8] != MAGIC {
        return Err(PersistError::BadMagic);
    }
    let u32_at =
        |i: usize| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    let u64_at = |i: usize| {
        let mut b = [0u8; 8];
        b.copy_from_slice(&bytes[i..i + 8]);
        u64::from_le_bytes(b)
    };
    let hash_at = |i: usize| {
        let mut b = [0u8; 32];
        b.copy_from_slice(&bytes[i..i + 32]);
        b
    };
    let format = u32_at(8);
    if format != FORMAT_VERSION {
        return Err(PersistError::UnsupportedVersion(format));
    }
    Ok(SnapshotHeader {
        format,
        content_hash: hash_at(12),
        state_hash: hash_at(44),
        now: SimTime(u64_at(76)),
        seed: u64_at(84),
    })
}

/// Write `sim` to `path` atomically (temporary file, then rename). Returns the header written.
pub fn write_snapshot(path: &Path, sim: &Simulation) -> Result<SnapshotHeader, PersistError> {
    let snap = sim.snapshot();
    let raw = postcard::to_allocvec(&snap)
        .map_err(|e| PersistError::Corrupt(format!("cannot encode world: {e}")))?;
    let header = SnapshotHeader {
        format: FORMAT_VERSION,
        content_hash: snap.content_hash,
        state_hash: *blake3::hash(&raw).as_bytes(),
        now: snap.now,
        seed: snap.seed,
    };
    let packed = zstd::encode_all(raw.as_slice(), 3)?;
    let tmp = path.with_extension("iesave.tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&encode_header(&header))?;
        f.write_all(&packed)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(header)
}

fn read_file(path: &Path) -> Result<Vec<u8>, PersistError> {
    let len = std::fs::metadata(path)?.len();
    if len > MAX_FILE_BYTES {
        return Err(PersistError::Corrupt(format!(
            "file is {len} bytes, over the {MAX_FILE_BYTES} byte limit"
        )));
    }
    Ok(std::fs::read(path)?)
}

/// Read only the header of a save.
pub fn read_header(path: &Path) -> Result<SnapshotHeader, PersistError> {
    let mut buf = [0u8; HEADER_LEN];
    let mut f = std::fs::File::open(path)?;
    let mut got = 0;
    while got < HEADER_LEN {
        let n = f.read(&mut buf[got..])?;
        if n == 0 {
            break;
        }
        got += n;
    }
    decode_header(&buf[..got])
}

/// Load a world from a save made with the same `content`.
pub fn read_snapshot(path: &Path, content: Arc<ContentDb>) -> Result<Simulation, PersistError> {
    decode_snapshot(&read_file(path)?, content)
}

pub(crate) fn decode_snapshot(
    bytes: &[u8],
    content: Arc<ContentDb>,
) -> Result<Simulation, PersistError> {
    let header = decode_header(bytes)?;
    if header.content_hash != content.content_hash {
        return Err(PersistError::ContentMismatch);
    }
    let mut raw = Vec::new();
    let decoder = zstd::stream::read::Decoder::new(&bytes[HEADER_LEN..])
        .map_err(|e| PersistError::Corrupt(format!("bad compressed data: {e}")))?;
    let read = decoder
        .take(MAX_WORLD_BYTES + 1)
        .read_to_end(&mut raw)
        .map_err(|e| PersistError::Corrupt(format!("bad compressed data: {e}")))?;
    if read as u64 > MAX_WORLD_BYTES {
        return Err(PersistError::Corrupt(
            "world is larger than the limit".into(),
        ));
    }
    if *blake3::hash(&raw).as_bytes() != header.state_hash {
        return Err(PersistError::Corrupt(
            "state hash does not match the contents".into(),
        ));
    }
    let snap: WorldSnapshot = postcard::from_bytes(&raw)
        .map_err(|e| PersistError::Corrupt(format!("cannot decode world: {e}")))?;
    Simulation::restore(content, snap).map_err(|e| match e {
        ie_sim::SimError::ContentMismatch => PersistError::ContentMismatch,
        ie_sim::SimError::BadSnapshot(why) => PersistError::Sim(why),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ie_sim::Unlimited;
    use proptest::prelude::*;

    fn content() -> Arc<ContentDb> {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packs/napoleon");
        Arc::new(ie_content::load_pack(&dir).unwrap())
    }

    fn tempdir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("ie-persist-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn roundtrip_preserves_the_state_hash_and_the_future() {
        let c = content();
        let mut sim = Simulation::new(Arc::clone(&c), 5).unwrap();
        let t = sim.now().saturating_add(30 * c.calendar.ticks_per_year());
        sim.advance(t, &mut Unlimited);
        let dir = tempdir("rt");
        let path = dir.join("a.iesave");
        let header = write_snapshot(&path, &sim).unwrap();
        assert_eq!(header.state_hash, sim.state_hash());
        assert_eq!(read_header(&path).unwrap(), header);
        let mut loaded = read_snapshot(&path, Arc::clone(&c)).unwrap();
        assert_eq!(loaded.state_hash(), sim.state_hash());
        let later = t.saturating_add(10 * c.calendar.ticks_per_year());
        sim.advance(later, &mut Unlimited);
        loaded.advance(later, &mut Unlimited);
        assert_eq!(loaded.state_hash(), sim.state_hash());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn damaged_files_are_errors_not_panics() {
        let c = content();
        let sim = Simulation::new(Arc::clone(&c), 5).unwrap();
        let dir = tempdir("bad");
        let path = dir.join("a.iesave");
        write_snapshot(&path, &sim).unwrap();
        let good = std::fs::read(&path).unwrap();
        assert!(decode_snapshot(&[], Arc::clone(&c)).is_err());
        assert_eq!(
            decode_snapshot(
                b"hello world this is not a save file at all",
                Arc::clone(&c)
            )
            .err(),
            Some(PersistError::BadMagic)
        );
        let mut flipped = good.clone();
        let last = flipped.len() - 5;
        flipped[last] ^= 0xff;
        assert!(decode_snapshot(&flipped, Arc::clone(&c)).is_err());
        assert!(decode_snapshot(&good[..good.len() / 2], Arc::clone(&c)).is_err());
        let mut other_version = good.clone();
        other_version[8] = 99;
        assert_eq!(
            decode_snapshot(&other_version, c).err(),
            Some(PersistError::UnsupportedVersion(99))
        );
        std::fs::remove_dir_all(dir).ok();
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]
        #[test]
        fn arbitrary_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..400), keep_magic in any::<bool>()) {
            let mut b = bytes;
            if keep_magic {
                let mut m = MAGIC.to_vec();
                m.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
                m.extend(b);
                b = m;
            }
            let _ = decode_snapshot(&b, content());
        }
    }
}
