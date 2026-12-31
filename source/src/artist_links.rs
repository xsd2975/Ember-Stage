//! Library-local reference records. Never extract a ZIP member to its archive path.
use super::*;
use std::io::{self, Read};

pub(super) struct Link {
    pub source: PathBuf,
    pub size: u64,
    pub crc: u32,
    member: Option<usize>,
    live: bool,
}
fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid library reference")
}
pub(super) fn lookup(file: &Path) -> io::Result<Option<Link>> {
    let Some(dir) = file.parent() else {
        return Ok(None);
    };
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
    if !name.starts_with("@=L-") && !name.starts_with("@=M-") {
        return Ok(None);
    }
    if fs::metadata(file)?.len() > 131072 {
        return Err(invalid());
    }
    let raw = fs::read_to_string(file)?;
    let fields: Vec<_> = raw.split('\t').collect();
    if fields.len() != 6 || fields[0] != "EmberLink1" {
        return Err(invalid());
    }
    let size = fields[1].parse().map_err(|_| invalid())?;
    if size == 0 || size > 512 << 20 {
        return Err(invalid());
    }
    let crc = fields[2].parse().map_err(|_| invalid())?;
    let member = if fields[3] == "-" {
        None
    } else {
        Some(fields[3].parse().map_err(|_| invalid())?)
    };
    let path = Path::new(fields[5]);
    let source = if name.starts_with("@=M-") {
        if !path
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
            || !path.starts_with("Originals")
        {
            return Err(invalid());
        }
        dir.join(path)
    } else {
        if !path.is_absolute() {
            return Err(invalid());
        }
        path.to_owned()
    };
    Ok(Some(Link {
        source,
        size,
        crc,
        member,
        live: fields[4] == "live",
    }))
}
impl Link {
    pub(super) fn read(&self) -> io::Result<Vec<u8>> {
        let f = fs::File::open(&self.source)?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(self.size as usize)
            .map_err(|_| io::ErrorKind::OutOfMemory)?;
        if let Some(idx) = self.member {
            let mut zip = zip::ZipArchive::new(f).map_err(|_| invalid())?;
            let entry = zip.by_index(idx).map_err(|_| invalid())?;
            if entry.size() != self.size || entry.crc32() != self.crc {
                return Err(invalid());
            }
            entry.take(self.size + 1).read_to_end(&mut bytes)?;
        } else {
            f.take(self.size + 1).read_to_end(&mut bytes)?;
        }
        if bytes.len() as u64 != self.size || crc32fast::hash(&bytes) != self.crc {
            return Err(invalid());
        }
        if self.live {
            if bytes.get(8..12) != Some(b"ns4l") {
                return Err(invalid());
            }
            bytes[8..12].copy_from_slice(b"ns4p");
        }
        Ok(bytes)
    }
}
pub(super) fn read(file: &Path, max: u64) -> io::Result<Vec<u8>> {
    match lookup(file)? {
        Some(link) if link.size <= max => link.read(),
        None if fs::metadata(file)?.len() <= max => fs::read(file),
        _ => Err(invalid()),
    }
}
pub(super) fn size(file: &Path) -> Option<u64> {
    if let Some(link) = lookup(file).ok()? {
        let meta = fs::metadata(link.source).ok()?;
        return (meta.is_file() && (link.member.is_some() || meta.len() == link.size))
            .then_some(link.size);
    }
    fs::metadata(file).ok().map(|m| m.len())
}
#[no_mangle]
pub unsafe extern "C" fn em_link_read(path: *const c_char, out: *mut u8, cap: usize) -> u64 {
    std::panic::catch_unwind(|| {
        let file = Path::new(CStr::from_ptr(path).to_str().ok()?);
        if out.is_null() {
            return size(file);
        }
        let b = read(file, cap as u64).ok()?;
        std::ptr::copy_nonoverlapping(b.as_ptr(), out, b.len());
        Some(b.len() as u64)
    })
    .ok()
    .flatten()
    .unwrap_or(0)
}
