// Optional, read-only SSD mirror of selected original compressed banks.
// Cache rows are built by warm_banks.py and never change the program's paths.
#[derive(Default)]
struct BankMirror {
    files: std::collections::HashMap<PathBuf, MirrorFile>,
}
struct MirrorFile {
    path: PathBuf,
    len: u64,
    stamp: u128,
    crc: u32,
}
fn read_bank_bytes(path: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::{ErrorKind, Read};
    let mut file = fs::File::open(path)?;
    let len = file.metadata()?.len();
    if len > 512 << 20 {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(len as usize)
        .map_err(|_| ErrorKind::OutOfMemory)?;
    bytes.resize(len as usize, 0);
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}
impl BankMirror {
    fn open(index: &Path) -> Option<Self> {
        let dir = index.parent()?;
        if !dir.is_absolute() || fs::metadata(index).ok()?.len() > 1024 * 1024 {
            return None;
        }
        let text = fs::read_to_string(index).ok()?;
        let mut map = Self::default();
        for line in text.lines() {
            let mut columns = line.split('\t');
            let original = PathBuf::from(columns.next()?);
            let len = columns.next()?.parse().ok()?;
            let stamp = columns.next()?.parse().ok()?;
            let crc = columns.next()?.parse().ok()?;
            let name = columns.next()?;
            if name.len() != 64 || !name.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            map.files.insert(
                original,
                MirrorFile {
                    path: dir.join(name),
                    len,
                    stamp,
                    crc,
                },
            );
        }
        Some(map)
    }
    fn cached(&self, file: &Path) -> Option<Vec<u8>> {
        let entry = self.files.get(file)?;
        let meta = fs::metadata(file).ok()?;
        let stamp = meta
            .modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_nanos();
        if meta.len() != entry.len
            || stamp != entry.stamp
            || fs::metadata(&entry.path).ok()?.len() != entry.len
        {
            return None;
        }
        let bytes = read_bank_bytes(&entry.path).ok()?;
        (crc32fast::hash(&bytes) == entry.crc).then_some(bytes)
    }
    fn read(&self, file: &Path) -> std::io::Result<Vec<u8>> {
        self.cached(file).map_or_else(|| read_bank_bytes(file), Ok)
    }
}
#[no_mangle]
pub unsafe extern "C" fn em_map_cache(cache: &mut Cache, path: *const c_char) {
    if let Ok(index) = CStr::from_ptr(path).to_str() {
        cache.2 = BankMirror::open(Path::new(index)).unwrap_or_default();
    }
}
