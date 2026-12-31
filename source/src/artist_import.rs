//! Stage incoming files in a private directory on the editor's worker.
//! Archive paths are labels only. The caller publishes the completed directory.
use super::*;
use drawbar_format::{formats, from_stream};
use std::{
    collections::{BTreeMap, HashSet},
    io::{Read, Write},
};
type Fallible<T> = Result<T, String>;
type Progress = extern "C" fn(*mut std::ffi::c_void, i32) -> bool;
const MAX: u64 = 512 << 20;
fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn stem(path: &Path) -> &str {
    path.file_stem()
        .and_then(|v| v.to_str())
        .unwrap_or("Untitled")
}
fn ext(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}
fn archive(x: &str) -> bool {
    if formats::by_extension(x).is_some() {
        return false;
    }
    x == "zip"
        || (x.starts_with('n')
            && (x.ends_with("bundle") || x.ends_with("bank") || x.ends_with('b')))
}
fn supported(x: &str) -> bool {
    archive(x) || formats::by_extension(x).is_some()
}
// A folder can also contain unrelated ZIP files. Only pass archives with
// recognized member names to the full reader.
fn folder_member(path: &Path) -> bool {
    let suffix = ext(path);
    if formats::by_extension(&suffix).is_some() {
        return true;
    }
    if !archive(&suffix) {
        return false;
    }
    if suffix == "ns4b" || suffix.ends_with("bundle") {
        return true;
    }
    fs::File::open(path)
        .ok()
        .and_then(|f| zip::ZipArchive::new(f).ok())
        .is_some_and(|z| {
            z.file_names().any(|name| {
                name == "Update Nord Stage 4 OS v1.68.exe"
                    || formats::by_extension(&ext(Path::new(name))).is_some()
            })
        })
}
fn clean(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .take(78)
        .collect::<String>()
        .trim_matches([' ', '.'])
        .to_string()
}
fn label(s: &str) -> String {
    let x = clean(s);
    if x.is_empty() {
        "Imported".into()
    } else {
        x
    }
}
fn name_for_file(s: &str) -> String {
    let mut x = label(s);
    let base = x.split('.').next().unwrap().to_ascii_uppercase();
    if matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || base.starts_with("COM")
        || base.starts_with("LPT")
    {
        x.insert(0, '_');
    }
    x
}
fn canonical(stem: &str, size: u64, piano: bool) -> String {
    if let Some((code, _)) = stem.split_once(" - ").filter(|(c, _)| !c.starts_with('-')) {
        for line in include_str!("sound_names.tsv").lines() {
            let mut f = line.split('\t');
            if f.next() == Some(code) && f.next().and_then(|s| s.parse().ok()) == Some(size) {
                return f.next().unwrap().into();
            }
        }
    }
    if let Some((_, tail)) = stem
        .split_once(" - ")
        .filter(|(s, _)| s.ends_with("Sound Bank"))
    {
        return tail.to_string();
    }
    if piano {
        stem.replace('_', " ")
    } else {
        stem.into()
    }
}
fn program_refs(p: &Program) -> Vec<String> {
    let s = routing(p).scenes;
    let mask = s[0].layers | s[1].layers;
    let mut ids = vec![];
    for (j, a) in [&p.piano_a, &p.piano_b].iter().enumerate() {
        if mask & (4 << j) != 0 {
            ids.push(format!("P{:08x}", a.model_id.id()));
        }
    }
    for (j, a) in [
        &p.synth_a_performance,
        &p.synth_b_performance,
        &p.synth_c_performance,
    ]
    .iter()
    .enumerate()
    {
        if mask & (16 << j) != 0 && !a.samples_analog && !a.extern_enabled {
            ids.push(format!("S{:08x}", a.sample_id.id()));
        }
    }
    ids
}
fn bank_slot(data: &[u8]) -> String {
    let bank = u16::from_le_bytes([data[12], data[13]]);
    let slot = u16::from_le_bytes([data[14], data[15]]);
    if bank < 8 && slot < 64 {
        format!(
            "{}:{}{}",
            char::from(b'A' + bank as u8),
            slot / 8 + 1,
            slot % 8 + 1
        )
    } else {
        "—".into()
    }
}
struct Batch<'a> {
    dir: &'a Path,
    mode: u8,
    origin: String,
    source_log: String,
    member: Option<usize>,
    title: String,
    rows: Vec<String>,
    sounds: Vec<(String, u64, String)>,
    files: HashSet<String>,
    existing: BTreeMap<(String, u64, String), String>,
    hash: crc32fast::Hasher,
    total: u64,
    notify: Progress,
    ctx: *mut std::ffi::c_void,
}
impl Batch<'_> {
    fn progress(&self, n: i32) -> Fallible<()> {
        if (self.notify)(self.ctx, n) {
            Ok(())
        } else {
            Err("Import cancelled".into())
        }
    }
    fn read(&mut self, source: impl Read, n: u64) -> Fallible<Vec<u8>> {
        if n == 0 || n > MAX || self.total + n > 8 << 30 || self.rows.len() >= 8192 {
            return Err("Unsupported import size".into());
        }
        self.total += n;
        let mut v = vec![];
        v.try_reserve_exact(n as usize).map_err(error)?;
        let mut r = source.take(n + 1);
        let mut block = [0; 65536];
        loop {
            self.progress(-1)?;
            let len = r.read(&mut block).map_err(error)?;
            if len == 0 {
                break;
            }
            v.extend_from_slice(&block[..len]);
        }
        if v.len() as u64 != n {
            return Err("Incomplete file".into());
        }
        Ok(v)
    }
    // Library downloads and backup members often differ only in CBIN slot.
    // Compare every other byte before reusing the library-relative path.
    fn identical(&self, rel: &str, data: &[u8]) -> bool {
        let Some(root) = self.dir.parent() else {
            return false;
        };
        let Ok(mut f) = fs::File::open(root.join(rel)) else {
            return false;
        };
        if data.len() < 44 || !f.metadata().is_ok_and(|m| m.len() == data.len() as u64) {
            return false;
        }
        let mut buf = [0u8; 65536];
        for (i, block) in data.chunks(buf.len()).enumerate() {
            if f.read_exact(&mut buf[..block.len()]).is_err() {
                return false;
            }
            if i == 0 {
                buf[12..16].copy_from_slice(&block[12..16]);
            }
            if &buf[..block.len()] != block {
                return false;
            }
        }
        true
    }
    fn item(&mut self, path: &Path, mut data: Vec<u8>) -> Fallible<()> {
        let title = stem(path);
        let source_crc = crc32fast::hash(&data);
        let name = name_for_file(title);
        let mut suffix = ext(path);
        let mut kind = "Info";
        let mut code = suffix.to_ascii_uppercase();
        let mut refs = vec![];
        let mut info = String::new();
        let detail;
        self.hash.update(path.to_string_lossy().as_bytes());
        self.hash.update(&data);
        match suffix.as_str() {
            "ns4p" | "ns4l" => {
                let live = suffix == "ns4l";
                if live {
                    if data.len() != 868 {
                        return Err("Invalid Live slot".into());
                    }
                    ns4::live::read_from(&mut Cursor::new(&data)).map_err(error)?;
                    if self.mode == 0 {
                        fs::write(
                            self.dir.join(format!("original-{}.ns4l", self.rows.len())),
                            &data,
                        )
                        .map_err(error)?;
                    }
                    data[8..12].copy_from_slice(b"ns4p");
                    suffix = "ns4p".into();
                }
                let (p, version) = decode(&data)?;
                refs = program_refs(&p);
                kind = if live { "Live" } else { "Program" };
                code = if live {
                    format!("Live {}", 1 + u32::from(data[14]))
                } else {
                    bank_slot(&data)
                };
                detail = format!(
                    "Stage 4  /  {}.{:02}  /  Category {}",
                    version / 100,
                    version % 100,
                    u16::from_le_bytes([data[16], data[17]])
                );
            }
            "ns4o" | "ns4n" | "ns4y" => {
                let sec = match suffix.as_str() {
                    "ns4o" => 0,
                    "ns4n" => 1,
                    _ => 2,
                };
                let (_, _, ids) =
                    crate::section::decode(&data, sec).ok_or("Invalid Stage 4 section preset")?;
                kind = ["Organ", "Piano", "Synth"][sec as usize];
                detail = format!("Stage 4  /  {kind} preset");
                code = bank_slot(&data);
                for id in ids.into_iter().filter(|id| *id != 0) {
                    refs.push(format!("{}{id:08x}", if sec == 1 { 'P' } else { 'S' }));
                }
            }
            "npno" => {
                let lib =
                    formats::npno::Piano::read_from(&mut Cursor::new(&data)).map_err(error)?;
                kind = "Keys";
                detail = format!("Piano  /  {}", lib.name().map_err(error)?.0);
            }
            _ => {
                let entity = from_stream(&mut Cursor::new(&data)).map_err(error)?;
                let id = entity.identity();
                if formats::by_extension(&suffix).map(|x| x.tag) != Some(id.format) {
                    return Err("File type does not match its contents".into());
                }
                detail = format!("{}  /  {} bytes", id.kind, data.len());
                if let drawbar_format::Entity::Sample(sample) = &entity {
                    suffix = sample.layout().map_err(error)?.extension().to_string();
                    code = suffix.to_ascii_uppercase();
                    kind = "Sample";
                }
                if kind == "Info" {
                    info = format!("{name}\n{detail}\n\n");
                    if let Some(reg) = entity.registry() {
                        for f in reg.field_values() {
                            info.push_str(&format!("{}  =  {}\n", f.name, f.value));
                        }
                    } else {
                        info.push_str("Container verified. No editable fields for this format.\n");
                        for (i, block) in data.chunks(16).take(128).enumerate() {
                            info.push_str(&format!("\n{:04X}   ", 16 * i));
                            for b in block {
                                info.push_str(&format!("{b:02X} "));
                            }
                        }
                    }
                }
            }
        }
        let mut file = format!("{name}.{suffix}");
        if !self.files.insert(file.to_lowercase()) {
            file = format!("{name} - {}.{suffix}", self.rows.len());
            if !self.files.insert(file.to_lowercase()) {
                return Err("Duplicate import name".into());
            }
        }
        if !info.is_empty() {
            fs::write(self.dir.join(format!("{file}.txt")), info).map_err(error)?;
        }
        if matches!(suffix.as_str(), "npno" | "nsmp4") {
            if title.contains(['\t', '\n', '\r']) {
                return Err("Invalid instrument name".into());
            }
            let key = canonical(title, data.len() as u64, kind == "Keys");
            let bytes = data.len() as u64;
            if let Some(rel) = self.existing.get(&(key.clone(), bytes, suffix.clone())) {
                if self.mode == 0
                    && !rel.starts_with("Artist Programs/@")
                    && self.identical(rel, &data)
                {
                    file = format!("@library/{rel}");
                }
            }
            self.sounds.push((key, bytes, file.clone()));
        }
        if self.mode != 0 {
            self.reference(&file, data.len(), source_crc, kind == "Live")?;
            // Panel type switching must not decompress a piano on the UI thread.
            if kind == "Keys" && data.len() >= 80 {
                fs::write(self.dir.join(format!("{file}.header")), &data[..80]).map_err(error)?;
            }
        } else if !file.starts_with("@library/") {
            let mut f = fs::File::create_new(self.dir.join(&file)).map_err(error)?;
            for chunk in data.chunks(1 << 20) {
                self.progress(-1)?;
                f.write_all(chunk).map_err(error)?;
            }
        }
        self.rows.push(format!(
            "{kind}\t{code}\t{}\t{file}\t{}\t{}\n",
            label(title),
            detail.replace(['\n', '\t', '\r'], " "),
            refs.join(",")
        ));
        Ok(())
    }
    fn reference(&self, file: &str, size: usize, crc: u32, live: bool) -> Fallible<()> {
        let member = self.member.map_or("-".into(), |n| n.to_string());
        let kind = if live { "live" } else { "file" };
        let mut f = fs::File::create_new(self.dir.join(file)).map_err(error)?;
        write!(
            f,
            "EmberLink1\t{size}\t{crc}\t{member}\t{kind}\t{}",
            self.origin
        )
        .map_err(error)
    }
    fn import(&mut self, paths: &[&str]) -> Fallible<String> {
        for (i, path) in paths.iter().enumerate() {
            let file = Path::new(path);
            self.member = None;
            if path.contains(['\r', '\n', '\t']) || !file.is_absolute() {
                return Err("Invalid source path".into());
            }
            self.origin = path.to_string();
            if self.mode != 0 {
                self.hash.update(path.as_bytes());
            }
            let mut staged = PathBuf::new();
            if self.mode == 2 {
                let root = self
                    .dir
                    .parent()
                    .ok_or("No library")?
                    .canonicalize()
                    .map_err(error)?;
                if file.canonicalize().map_err(error)?.starts_with(root)
                    || !file.symlink_metadata().map_err(error)?.is_file()
                {
                    return Err(
                        "Move only accepts regular files outside the current library.".into(),
                    );
                }
                self.origin = format!(
                    "Originals/{i:04}/{}",
                    file.file_name().unwrap().to_string_lossy()
                );
                staged = self.dir.join(&self.origin);
                fs::create_dir_all(staged.parent().unwrap()).map_err(error)?;
                let mut from = fs::File::open(file).map_err(error)?;
                let mut to = fs::File::create_new(&staged).map_err(error)?;
                let mut block = vec![0u8; 1 << 20];
                loop {
                    self.progress(-1)?;
                    let n = from.read(&mut block).map_err(error)?;
                    if n == 0 {
                        break;
                    }
                    to.write_all(&block[..n]).map_err(error)?;
                }
                to.sync_all().map_err(error)?;
            }
            self.source_log
                .push_str(&format!("{path}\t{}\n", self.origin));
            let file = if self.mode == 2 {
                staged.as_path()
            } else {
                file
            };
            let input = fs::File::open(file).map_err(error)?;
            let size = input.metadata().map_err(error)?.len();
            if archive(&ext(file)) {
                let mut z = zip::ZipArchive::new(input).map_err(error)?;
                if z.len() > 16384 {
                    return Err("Archive has too many entries".into());
                }
                let before = self.rows.len();
                if z.by_name("Update Nord Stage 4 OS v1.68.exe").is_ok() {
                    if wave::read_zip(file).is_none() {
                        return Err("Invalid Stage 4 OS update".into());
                    }
                    let bytes = fs::read(file).map_err(error)?;
                    self.hash.update(&bytes);
                    let dest = self.dir.join("Stage 4 OS.zip");
                    if self.mode == 0 {
                        fs::write(&dest, bytes).map_err(error)?;
                    } else {
                        self.reference(
                            "Stage 4 OS.zip",
                            bytes.len(),
                            crc32fast::hash(&bytes),
                            false,
                        )?;
                    }
                    fs::write(
                        self.dir.join("Stage 4 OS.zip.txt"),
                        concat!(
                            "Stage 4 OS 1.68\n\nVerified wavetable data. No updater was executed.",
                            "\nReload the Program to use the local tables."
                        ),
                    )
                    .map_err(error)?;
                    self.rows.push("Info\tOS\tStage 4 OS 1.68\tStage 4 OS.zip\tVerified OS update  /  Reload Program to use tables\t\n".into());
                    continue;
                }
                for j in 0..z.len() {
                    let e = z.by_index(j).map_err(error)?;
                    let pct = e.data_start().saturating_mul(100) / size.max(1);
                    self.progress(((i * 100 + pct.min(99) as usize) / paths.len()) as i32)?;
                    if e.is_dir() || e.name().starts_with("__MACOSX/") {
                        continue;
                    }
                    let name = e.enclosed_name().ok_or("Invalid archive path")?;
                    if stem(&name).starts_with("._") || formats::by_extension(&ext(&name)).is_none()
                    {
                        continue;
                    }
                    let n = e.size();
                    self.member = Some(j);
                    let data = self.read(e, n)?;
                    self.item(&name, data)
                        .map_err(|e| format!("{}: {e}", name.display()))?;
                }
                if self.rows.len() == before {
                    return Err("No supported Nord files in this archive".into());
                }
            } else {
                self.progress((i * 100 / paths.len()) as i32)?;
                let data = self.read(input, size)?;
                self.item(file, data)
                    .map_err(|e| format!("{}: {e}", stem(file)))?;
            }
        }
        if self.rows.is_empty() {
            return Err("No Nord files selected".into());
        }
        let id = format!(
            "@{}{}-{:08x}",
            match self.mode {
                1 => "=L-",
                2 => "=M-",
                _ if self.title.starts_with("=L-") || self.title.starts_with("=M-") => "=C-",
                _ => "",
            },
            self.title.chars().take(35).collect::<String>(),
            self.hash.clone().finalize()
        );
        fs::write(self.dir.join("sources.tsv"), &self.source_log).map_err(error)?;
        let mut index = String::new();
        for (name, size, file) in &self.sounds {
            if let Some(rel) = file.strip_prefix("@library/") {
                index.push_str(&format!("{name}\t{size}\t{rel}\n"));
            } else {
                index.push_str(&format!("{name}\t{size}\tArtist Programs/{id}/{file}\n"));
            }
        }
        fs::write(self.dir.join("instruments.tsv"), index).map_err(error)?;
        fs::write(
            self.dir.join("import.tsv"),
            format!("{}\n{}", self.title, self.rows.concat()),
        )
        .map_err(error)?;
        Ok(id)
    }
}

fn sound_index(root: &Path) -> Fallible<String> {
    let mut lines = BTreeMap::new();
    let mut ambiguous = HashSet::new();
    let mut add = |name: &str, n: u64, path: &Path| {
        let suffix = ext(path);
        if !matches!(suffix.as_str(), "npno" | "nsmp4") || name.contains(['\n', '\t', '\r']) {
            return;
        }
        let key = (suffix, library_id(name));
        let rel = path.to_string_lossy().replace('\\', "/");
        if rel.contains(['\n', '\t', '\r']) {
            return;
        }
        let value = lines
            .entry(key.clone())
            .or_insert_with(|| (name.to_string(), n, rel));
        if value.0 != name || value.1 != n {
            ambiguous.insert(key);
        }
    };
    for (folder, suffix) in [("Piano Library", "npno"), ("Sample Library 4", "nsmp4")] {
        let mut pending = vec![root.join(folder)];
        while let Some(dir) = pending.pop() {
            for e in fs::read_dir(dir).into_iter().flatten().flatten() {
                let Ok(t) = e.file_type() else { continue };
                let file = e.path();
                if t.is_dir() && file.components().count() < root.components().count() + 12 {
                    pending.push(file);
                    continue;
                }
                if !t.is_file() || ext(&file) != suffix {
                    continue;
                }
                let Ok(meta) = e.metadata() else { continue };
                let name = canonical(stem(&file), meta.len(), suffix == "npno");
                add(&name, meta.len(), file.strip_prefix(root).map_err(error)?);
            }
        }
    }
    let mut folders: Vec<_> = fs::read_dir(root.join("Artist Programs"))
        .map_err(error)?
        .flatten()
        .map(|e| e.path())
        .collect();
    folders.sort();
    for dir in folders {
        let index = dir.join("instruments.tsv");
        if !fs::metadata(&index).is_ok_and(|s| s.len() <= 8 << 20) {
            continue;
        }
        let Ok(text) = fs::read_to_string(index) else {
            continue;
        };
        for line in text.lines() {
            let mut row = line.split('\t');
            let (Some(name), Some(n), Some(rel)) = (
                row.next(),
                row.next().and_then(|s| s.parse::<u64>().ok()),
                row.next(),
            ) else {
                continue;
            };
            let path = Path::new(rel);
            if path
                .components()
                .all(|v| matches!(v, std::path::Component::Normal(_)))
                && links::size(&root.join(path)) == Some(n)
            {
                add(name, n, path);
            }
        }
    }
    let mut result = String::new();
    for (key, (name, n, path)) in lines {
        if !ambiguous.contains(&key) {
            result.push_str(&format!("{name}\t{n}\t{path}\n"));
        }
    }
    Ok(result)
}
fn ffi_out(out: *mut c_char, cap: usize, s: &str) {
    let mut n = s.len().min(cap - 1);
    while !s.is_char_boundary(n) {
        n -= 1;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(s.as_ptr(), out.cast(), n);
        *out.add(n) = 0;
    }
}
#[no_mangle]
pub unsafe extern "C" fn em_import_ext(x: *const c_char) -> bool {
    supported(&CStr::from_ptr(x).to_string_lossy().to_ascii_lowercase())
}
#[no_mangle]
pub unsafe extern "C" fn em_import_patterns(out: *mut c_char, cap: usize) {
    let mut names = vec![
        "*.ns4b".to_owned(),
        "*.n*bundle".into(),
        "*.n*bank".into(),
        "*.n*b".into(),
        "*.zip".into(),
        "*.nsmp3".into(),
        "*.nsmp4".into(),
        "*.emberpreset".into(),
    ];
    names.extend(formats::all().map(|f| format!("*.{}", f.tag.trim_end_matches('\0'))));
    ffi_out(out, cap, &names.join(";"));
}
#[no_mangle]
pub unsafe extern "C" fn em_import(
    mode: u8,
    input: *const c_char,
    target: *const c_char,
    notify: Progress,
    ctx: *mut std::ffi::c_void,
    out: *mut c_char,
    cap: usize,
) -> bool {
    let result = std::panic::catch_unwind(|| -> Fallible<String> {
        if mode > 2 {
            return Err("Unknown storage mode".into());
        }
        let dir = PathBuf::from(CStr::from_ptr(target).to_str().map_err(error)?);
        let input = CStr::from_ptr(input).to_str().map_err(error)?;
        if input.is_empty() {
            let root = dir.parent().ok_or("Invalid index location")?;
            fs::write(&dir, sound_index(root)?).map_err(error)?;
            return Ok(String::new());
        }
        let mut files: Vec<_> = input.lines().collect();
        files.sort_unstable();
        files.dedup();
        let title = if files.len() == 1 {
            let file = Path::new(files[0]);
            if file.is_dir() {
                label(
                    file.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("Folder"),
                )
            } else {
                label(stem(file))
            }
        } else {
            label(
                Path::new(files[0])
                    .parent()
                    .and_then(Path::file_name)
                    .and_then(|s| s.to_str())
                    .unwrap_or("Dropped files"),
            )
        };
        let mut expanded = vec![];
        for path in files {
            let file = Path::new(path);
            if file.is_dir() {
                let mut pending = vec![file.to_owned()];
                while let Some(dir) = pending.pop() {
                    if !notify(ctx, -1) {
                        return Err("Import cancelled".into());
                    }
                    for entry in fs::read_dir(dir).map_err(error)? {
                        let entry = entry.map_err(error)?;
                        let t = entry.file_type().map_err(error)?;
                        let f = entry.path();
                        if t.is_dir()
                            && f.components().count() < file.components().count() + 8
                            && !stem(&f).starts_with(['.', '@'])
                        {
                            pending.push(f);
                        } else if t.is_file() && !stem(&f).starts_with('.') && folder_member(&f) {
                            expanded.push(f.to_str().ok_or("Unsupported path")?.to_owned());
                        }
                        if expanded.len() + pending.len() > 8192 {
                            return Err("Select a smaller bank folder".into());
                        }
                    }
                }
            } else {
                expanded.push(path.to_string());
            }
        }
        expanded.sort();
        expanded.dedup();
        let paths: Vec<_> = expanded.iter().map(String::as_str).collect();
        if paths.is_empty() {
            return Err("No supported Nord files in the selected folder".into());
        }
        let root = dir.parent().ok_or("Missing library root")?;
        let mut existing = BTreeMap::new();
        for line in sound_index(root)?.lines() {
            let mut fields = line.split('\t');
            if let (Some(name), Some(size), Some(rel)) = (
                fields.next(),
                fields.next().and_then(|n| n.parse().ok()),
                fields.next(),
            ) {
                existing.insert((name.to_owned(), size, ext(Path::new(rel))), rel.to_owned());
            }
        }
        Batch {
            mode,
            origin: String::new(),
            source_log: String::new(),
            member: None,
            existing,
            dir: &dir,
            title,
            rows: vec![],
            sounds: vec![],
            files: HashSet::new(),
            hash: crc32fast::Hasher::new(),
            total: 0,
            notify,
            ctx,
        }
        .import(&paths)
    })
    .unwrap_or_else(|_| Err("Unable to read this Nord file".into()));
    let ok = result.is_ok();
    ffi_out(out, cap, &result.unwrap_or_else(|e| e));
    ok
}

// Display only. A name in this list never stands in for an installed instrument.
#[no_mangle]
pub unsafe extern "C" fn em_sound_name(id: u32, piano: bool, out: *mut c_char, cap: usize) {
    static NAMES: std::sync::OnceLock<BTreeMap<(bool, u32), &'static str>> =
        std::sync::OnceLock::new();
    let names = NAMES.get_or_init(|| {
        include_str!("sound_names.tsv")
            .lines()
            .filter_map(|line| {
                let mut fields = line.split('\t');
                let code = fields.next()?;
                let name = fields.nth(1)?;
                Some((
                    (
                        code.trim_start_matches('-').starts_with('P'),
                        library_id(name),
                    ),
                    name,
                ))
            })
            .collect()
    });
    ffi_out(out, cap, names.get(&(piano, id)).copied().unwrap_or(""));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;

    extern "C" fn always(_: *mut std::ffi::c_void, _: i32) -> bool {
        true
    }

    #[test]
    fn import_single_and_folder() {
        use drawbar_format::cbin::{Cbin, Header, RawBody};
        let dir = std::env::temp_dir().join(format!(
            "ember-import-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let input = dir.join("Bank C");
        let stage = dir.join("scratch");
        fs::create_dir_all(&input).unwrap();
        fs::create_dir(&stage).unwrap();
        fs::create_dir(dir.join("Artist Programs")).unwrap();
        let save = |ext: &str, body: Vec<u8>, version: u32| {
            let mut d = Cursor::new(Vec::new());
            Cbin {
                header: Header::new(ext, (2, 0), version),
                body: RawBody(body),
            }
            .write_to(&mut d)
            .unwrap();
            fs::write(input.join(format!("Test.{ext}")), d.into_inner()).unwrap();
        };
        let body = init_data()[44..].to_vec();
        save("ns4p", body.clone(), 313);
        save("ns4l", body, 313);
        save("ns4t", vec![0; 80], 313);
        let run = |path: &Path, stage: &Path, mode: u8| {
            let src = CString::new(path.to_str().unwrap()).unwrap();
            let dest = CString::new(stage.to_str().unwrap()).unwrap();
            let mut out = [0; 256];
            let ok = unsafe {
                em_import(
                    mode,
                    src.as_ptr(),
                    dest.as_ptr(),
                    always,
                    std::ptr::null_mut(),
                    out.as_mut_ptr(),
                    out.len(),
                )
            };
            (
                ok,
                unsafe { CStr::from_ptr(out.as_ptr()) }
                    .to_string_lossy()
                    .into_owned(),
            )
        };
        let (ok, msg) = run(&input, &stage, 0);
        assert!(ok, "{msg}");
        let rows = fs::read_to_string(stage.join("import.tsv")).unwrap();
        assert!(
            rows.contains("Program\tC:11")
                && rows.contains("Live\tLive 1")
                && rows.contains("Info\tNS4T"),
            "{rows}"
        );
        let lib = dir.join("library");
        fs::create_dir_all(lib.join("Artist Programs")).unwrap();
        let scratch = lib.join("scratch");
        let original = input.join("Test.ns4p");
        let bytes = fs::read(&original).unwrap();
        for mode in [1, 2] {
            fs::create_dir(&scratch).unwrap();
            let (ok, id) = run(&input, &scratch, mode);
            assert!(ok, "{id}");
            let batch = lib.join("Artist Programs").join(id);
            fs::rename(&scratch, &batch).unwrap();
            let manifest = fs::read_to_string(batch.join("import.tsv")).unwrap();
            let program = batch.join(
                manifest
                    .lines()
                    .find(|s| s.starts_with("Program\t"))
                    .unwrap()
                    .split('\t')
                    .nth(3)
                    .unwrap(),
            );
            assert!(fs::metadata(&program).unwrap().len() < 868);
            assert_eq!(links::read(&program, 868).unwrap(), bytes);
            let live = fs::read_to_string(batch.join("import.tsv"))
                .unwrap()
                .lines()
                .find(|s| s.starts_with("Live\t"))
                .unwrap()
                .split('\t')
                .nth(3)
                .unwrap()
                .to_owned();
            assert_eq!(
                &links::read(&batch.join(live), 868).unwrap()[8..12],
                b"ns4p"
            );
            fs::write(&original, [1u8; 868]).unwrap();
            assert_eq!(links::read(&program, 868).is_ok(), mode == 2);
            fs::remove_file(&original).unwrap();
            assert_eq!(links::size(&program).is_some(), mode == 2);
            fs::write(&original, &bytes).unwrap();
        }
        let invalid = input.join("Bad.ns4p");
        fs::write(&invalid, [0u8; 868]).unwrap();
        assert!(!run(&invalid, &stage, 0).0);
        assert!(!stage.join("Bad.ns4p").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn program_references_use_recalled_layers_in_both_scenes() {
        let mut p = Program::try_from([0u8; 824]).unwrap();
        p.piano_section_enabled = true;
        p.synth_section_enabled_scene_2 = true;
        assert_eq!(program_refs(&p), ["P00000000", "S00000000"]);
        p.synth_a_performance.samples_analog = true;
        assert_eq!(program_refs(&p), ["P00000000"]);
        p.piano_section_enabled = false;
        assert!(program_refs(&p).is_empty());
    }

    #[test]
    fn extension_coverage() {
        for f in formats::all() {
            let ext = f.tag.trim_end_matches('\0');
            assert!(supported(ext) && !archive(ext), "{ext}");
        }
        for x in ["nsmp3", "nsmp4", "zip", "ns4b", "ns4pbundle", "ns4ybundle"] {
            assert!(supported(x));
        }
        assert!(!supported("exe"));
        assert_eq!(
            canonical("P0313 - Royal Grand 3D XL 6.1", 218155972, true),
            "Royal Grand 3D XL 6.1"
        );
    }
}
