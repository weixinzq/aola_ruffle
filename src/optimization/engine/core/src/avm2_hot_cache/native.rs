//! Packed Windows x64 leaf kernels. A file record must pass the closed
//! arithmetic grammar before it enters an executable page. Each lookup also
//! compares the complete kernel emitted for this particular verified method.
use crate::avm2::hot_method::is_emitted_leaf;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::Mutex;
use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_READWRITE,
    VirtualAlloc, VirtualFree, VirtualProtect,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const MAGIC: &[u8; 8] = b"AOLAX641";
const MAX_KERNELS: usize = 256;
const MAX_LEN: usize = 128;
const MAX_BYTES: usize = MAGIC.len() + MAX_KERNELS * (1 + MAX_LEN);
type Leaf = extern "win64" fn(i32, i32) -> i32;

pub(crate) struct NativePage(NonNull<std::ffi::c_void>);
// SAFETY: constructed pages are immutable and executable. Drop releases the
// mapping only after all owners are gone. Global cache entries live in OnceLock.
unsafe impl Send for NativePage {}
unsafe impl Sync for NativePage {}

impl NativePage {
    pub(crate) fn single(code: &[u8]) -> Option<Self> {
        if !is_emitted_leaf(code) { return None; }
        Self::copy_verified(code)
    }

    fn copy_verified(bytes: &[u8]) -> Option<Self> {
        if bytes.is_empty() { return None; }
        // SAFETY: copy into fresh private RW memory, then revoke write access
        // before publishing the mapping. Failure drops the allocation.
        unsafe {
            let address = VirtualAlloc(std::ptr::null(), bytes.len(), MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
            let page = Self(NonNull::new(address)?);
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), address.cast::<u8>(), bytes.len());
            let mut previous = 0;
            if VirtualProtect(address, bytes.len(), PAGE_EXECUTE_READ, &mut previous) == 0 ||
                FlushInstructionCache(GetCurrentProcess(), address, bytes.len()) == 0 {
                return None;
            }
            Some(page)
        }
    }

    // Only offsets recorded at the beginning of validated leaves may be used.
    unsafe fn entry(&self, offset: usize) -> Leaf {
        unsafe { std::mem::transmute(self.0.as_ptr().cast::<u8>().add(offset)) }
    }

    pub(crate) fn call(&self, args: [i32; 2]) -> i32 {
        // SAFETY: offset zero begins a validated leaf and self keeps it alive.
        let entry = unsafe { self.entry(0) };
        entry(args[0], args[1])
    }
}

impl Drop for NativePage {
    fn drop(&mut self) {
        unsafe { VirtualFree(self.0.as_ptr(), 0, MEM_RELEASE); }
    }
}

fn read_kernels(file: &File) -> io::Result<BTreeSet<Vec<u8>>> {
    let mut bytes = Vec::new();
    file.take((MAX_BYTES + 1) as u64).read_to_end(&mut bytes)?;
    let mut kernels = BTreeSet::new();
    if bytes.len() > MAX_BYTES || !bytes.starts_with(MAGIC) { return Ok(kernels); }
    let mut records = &bytes[MAGIC.len()..];
    for _ in 0..MAX_KERNELS {
        let Some((&length, rest)) = records.split_first() else { break };
        let Some((body, next)) = rest.split_at_checked(usize::from(length)) else { break };
        if body.len() <= MAX_LEN && is_emitted_leaf(body) {
            kernels.insert(body.to_vec());
        }
        records = next;
    }
    Ok(kernels)
}

pub(super) struct Cache {
    path: PathBuf,
    arena: Option<NativePage>,
    offsets: BTreeMap<Vec<u8>, usize>,
    pending: Mutex<BTreeSet<Vec<u8>>>,
}

impl Cache {
    pub(super) fn open(dir: &Path) -> Self {
        let path = dir.join("cache").join("avm2-win64-v1.bin");
        let mut cache = Self { path, arena: None, offsets: BTreeMap::new(), pending: Mutex::default() };
        if std::env::var_os("AOLA_AVM2_HOT_METHODS").is_some_and(|v| v != "1") {
            return cache;
        }
        let Ok(kernels) = File::open(&cache.path).and_then(|f| {
            f.try_lock_shared().map_err(io::Error::from)?;
            read_kernels(&f)
        }) else { return cache };
        let mut image = Vec::new();
        for code in kernels {
            // Each legal Win64 indirect-call entry is 16-byte aligned.
            image.resize(image.len().next_multiple_of(16), 0xcc);
            let offset = image.len();
            image.extend_from_slice(&code);
            cache.offsets.insert(code, offset);
        }
        cache.arena = NativePage::copy_verified(&image);
        if cache.arena.is_none() { cache.offsets.clear(); }
        cache
    }

    pub(super) fn find(&'static self, expected: &[u8]) -> Option<Leaf> {
        let offset = *self.offsets.get(expected)?;
        // SAFETY: the exact byte sequence was emitted for the live method,
        // validated on disk load, and lives in a process-lifetime RX mapping.
        Some(unsafe { self.arena.as_ref()?.entry(offset) })
    }

    pub(super) fn remember(&self, code: &[u8]) {
        if code.len() > MAX_LEN || self.offsets.contains_key(code) { return; }
        let mut pending = self.pending.lock().unwrap();
        if self.offsets.len() + pending.len() < MAX_KERNELS {
            pending.insert(code.to_vec());
        }
    }

    pub(super) fn flush(&self) -> io::Result<()> {
        let mut pending = self.pending.lock().unwrap();
        if pending.is_empty() { return Ok(()); }
        fs::create_dir_all(self.path.parent().expect("AVM2 cache directory"))?;
        let mut file = OpenOptions::new().create(true).truncate(false).read(true).write(true).open(&self.path)?;
        file.try_lock().map_err(io::Error::from)?;
        let mut kernels = read_kernels(&file)?;
        for code in pending.iter() {
            if kernels.len() >= MAX_KERNELS { break; }
            kernels.insert(code.clone());
        }
        let mut bytes = MAGIC.to_vec();
        for kernel in kernels {
            bytes.push(kernel.len() as u8);
            bytes.extend_from_slice(&kernel);
        }
        file.rewind()?;
        file.write_all(&bytes)?;
        file.set_len(bytes.len() as u64)?;
        pending.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aola_native_cache_accepts_exact_leaves_and_ignores_bad_records() {
        let dir = std::env::temp_dir().join(format!("aola-native-profile-{}", std::process::id()));
        let path = dir.join("cache/avm2-win64-v1.bin");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        // mov eax,ecx; xor eax,edx; ret, with the Win64 entry prefix.
        let good = [0xf3, 0x0f, 0x1e, 0xfa, 0x8b, 0xc1, 0x33, 0xc2, 0xc3];
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&[3, 1, 2, 3]);
        bytes.push(good.len() as u8);
        bytes.extend_from_slice(&good);
        bytes.extend_from_slice(&[8, 1, 2]);
        fs::write(&path, bytes).unwrap();
        assert_eq!(read_kernels(&File::open(&path).unwrap()).unwrap(), BTreeSet::from([good.to_vec()]));
        assert_eq!(NativePage::single(&good).unwrap().call([13, 7]), 10);
        assert!(NativePage::single(&[1, 2, 3]).is_none());
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir.join("cache")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
