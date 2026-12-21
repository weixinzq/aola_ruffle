//! Cross-session hints for the AVM2 specializer. A hint can only change when a
//! verified method is compiled. It never selects executable bytes or operands.
use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

#[cfg(all(windows, target_arch = "x86_64"))]
mod native;
#[cfg(all(windows, target_arch = "x86_64"))]
pub(crate) use native::NativePage;

const MAGIC: &[u8; 8] = b"AOLAHOT1";
const MAX_SHAPES: usize = 4096;
const MAX_BYTES: usize = MAGIC.len() + MAX_SHAPES * 8;

struct Profile {
    path: PathBuf,
    loaded: BTreeSet<u64>,
    pending: Mutex<BTreeSet<u64>>,
    #[cfg(all(windows, target_arch = "x86_64"))]
    native: native::Cache,
}

static PROFILE: OnceLock<Profile> = OnceLock::new();

fn decode(bytes: &[u8]) -> BTreeSet<u64> {
    if bytes.len() > MAX_BYTES || !bytes.starts_with(MAGIC) {
        return BTreeSet::new();
    }
    bytes[MAGIC.len()..].chunks_exact(8)
        .map(|b| u64::from_le_bytes(b.try_into().unwrap()))
        .collect()
}

fn read_profile(file: &File) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take((MAX_BYTES + 1) as u64).read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub fn initialize(data_dir: &Path) {
    PROFILE.get_or_init(|| {
        let path = data_dir.join("cache").join("avm2-hot-v1.bin");
        let loaded = File::open(&path).and_then(|f| {
            f.try_lock_shared().map_err(io::Error::from)?;
            read_profile(&f)
        }).map(|bytes| decode(&bytes)).unwrap_or_default();
        Profile {
            path, loaded, pending: Mutex::new(BTreeSet::new()),
            #[cfg(all(windows, target_arch = "x86_64"))]
            native: native::Cache::open(data_dir),
        }
    });
}

pub(crate) fn host_initialized() -> bool {
    PROFILE.get().is_some()
}

pub fn startup_shapes() -> usize {
    PROFILE.get().map_or(0, |p| p.loaded.len())
}

pub(crate) fn was_hot(key: u64) -> bool {
    PROFILE.get().is_some_and(|p| p.loaded.contains(&key))
}

pub(crate) fn record_hot(key: u64) {
    let Some(profile) = PROFILE.get() else { return };
    if !profile.loaded.contains(&key) {
        let mut pending = profile.pending.lock().unwrap();
        if pending.len() + profile.loaded.len() < MAX_SHAPES {
            pending.insert(key);
        }
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub(crate) fn cached_native(expected: &[u8]) -> Option<extern "win64" fn(i32, i32) -> i32> {
    PROFILE.get()?.native.find(expected)
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub(crate) fn record_native(code: &[u8]) {
    if let Some(profile) = PROFILE.get() { profile.native.remember(code); }
}

fn merge(path: &Path, pending: &BTreeSet<u64>) -> io::Result<()> {
    fs::create_dir_all(path.parent().expect("AVM2 cache directory"))?;
    let mut file = OpenOptions::new().create(true).truncate(false).read(true).write(true).open(path)?;
    // Another player can be closing against the same profile. Never block its
    // frame loop, and leave its data untouched if the lock is busy.
    file.try_lock().map_err(io::Error::from)?;
    let bytes = read_profile(&file)?;
    let valid_header = bytes.starts_with(MAGIC) && bytes.len() <= MAX_BYTES;
    let existing = decode(&bytes);
    let end = if valid_header { MAGIC.len() + (bytes.len() - MAGIC.len()) / 8 * 8 } else { 0 };
    file.set_len(end as u64)?;
    file.seek(SeekFrom::Start(end as u64))?;
    let mut batch = Vec::new();
    if !valid_header { batch.extend_from_slice(MAGIC); }
    let stored_slots = end.saturating_sub(MAGIC.len()) / 8;
    for key in pending.difference(&existing).take(MAX_SHAPES - stored_slots) {
        batch.extend_from_slice(&key.to_le_bytes());
    }
    file.write_all(&batch)
}

pub fn flush() -> io::Result<()> {
    let Some(profile) = PROFILE.get() else { return Ok(()) };
    #[cfg(all(windows, target_arch = "x86_64"))]
    let native_result = profile.native.flush();
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    let native_result = Ok(());
    let mut pending = profile.pending.lock().unwrap();
    if !pending.is_empty() {
        merge(&profile.path, &pending)?;
        pending.clear();
    }
    native_result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_foreign_and_truncated_hints() {
        assert!(decode(b"not a profile").is_empty());
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&17_u64.to_le_bytes());
        bytes.push(1);
        assert_eq!(decode(&bytes), BTreeSet::from([17]));
        bytes.resize(MAX_BYTES + 1, 0);
        assert!(decode(&bytes).is_empty());
    }

    #[test]
    fn merges_sessions_and_recovers_partial_last_record() {
        let root = std::env::temp_dir().join(format!("aola-hot-{}", std::process::id()));
        let path = root.join("profile.bin");
        fs::create_dir_all(&root).unwrap();
        fs::write(&path, MAGIC).unwrap();
        merge(&path, &BTreeSet::from([17, 25])).unwrap();
        OpenOptions::new().append(true).open(&path).unwrap().write_all(&[1, 2]).unwrap();
        merge(&path, &BTreeSet::from([25, 40])).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert_eq!(decode(&bytes), BTreeSet::from([17, 25, 40]));
        assert_eq!(bytes.len(), MAGIC.len() + 3 * 8);
        fs::remove_file(path).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
