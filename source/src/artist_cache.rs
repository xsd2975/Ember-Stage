use std::sync::{Arc, Mutex, OnceLock, Weak};

// Shared across plugin instances in this process. A weak global handle lets
// the last instance release the entire cache even in a long-lived DAW.
// 1408 MiB accommodates White Grand XL + Amber Upright XL and some synth
// samples. Previously every instance could retain an extra 800 MiB.
const PCM_LIMIT: usize = 1408 * 1024 * 1024;
// Windows can run out of commit even while several GiB of physical RAM are free.
// Ask only on the loader thread. Keep room for the host, effects and other jobs.
const LOW_MEMORY: &str = "Insufficient memory for samples";
const HEADROOM: usize = 128 << 20;
#[cfg(windows)]
pub(super) fn available_commit() -> usize {
    #[repr(C)]
    #[derive(Default)]
    struct MemoryStatus {
        length: u32,
        load: u32,
        total_phys: u64,
        avail_phys: u64,
        total_page: u64,
        avail_page: u64,
        total_virtual: u64,
        avail_virtual: u64,
        extended: u64,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(status: *mut MemoryStatus) -> i32;
    }
    let mut status = MemoryStatus {
        length: std::mem::size_of::<MemoryStatus>() as u32,
        ..Default::default()
    };
    // SAFETY: writable MEMORYSTATUSEX with dwLength initialized, valid throughout the call.
    if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
        return usize::MAX;
    }
    status
        .avail_page
        .min(status.avail_virtual)
        .try_into()
        .unwrap_or(usize::MAX)
}
#[cfg(not(windows))]
pub(super) fn available_commit() -> usize {
    usize::MAX
}

pub(super) struct Source(OnceLock<Result<(Box<Engine>, usize), String>>);
#[derive(PartialEq)]
struct FileKey {
    path: PathBuf,
    len: u64,
    modified: std::time::SystemTime,
    linked_crc: Option<u32>,
}
struct Entry {
    key: FileKey,
    // Eviction releases the cache's ownership. A bank still in use by
    // an active layer can be recovered without ever touching that layer.
    live: Weak<Source>,
    resident: Option<Arc<Source>>,
}
type Pool = Mutex<VecDeque<Entry>>;
pub struct Cache(Arc<Pool>, wave::Library, BankMirror);
impl Default for Cache {
    fn default() -> Self {
        static POOL: Mutex<Weak<Pool>> = Mutex::new(Weak::new());
        let mut global = POOL.lock().unwrap_or_else(|e| e.into_inner());
        let pool = global.upgrade().unwrap_or_else(|| {
            let new = Arc::new(Pool::default());
            *global = Arc::downgrade(&new);
            new
        });
        Self(pool, Default::default(), Default::default())
    }
}

fn pcm_bytes(engine: &Engine) -> usize {
    // Multiple synth zones can point to the same recording.
    let mut seen = std::collections::HashSet::new();
    engine
        .samples
        .iter()
        .filter(|s| seen.insert(Arc::as_ptr(&s.data)))
        .map(|s| s.data.capacity() * 2)
        .sum()
}

impl Cache {
    fn trim_idle(&self, mut needed: usize) {
        if needed == 0 {
            return;
        }
        let mut released = Vec::new();
        let mut pool = self.0.lock().unwrap_or_else(|e| e.into_inner());
        for item in pool.iter_mut().rev() {
            let Some(bank) = &item.resident else { continue };
            if Arc::strong_count(bank) != 1 {
                continue;
            }
            if let Some(Ok((_, size))) = bank.0.get() {
                needed = needed.saturating_sub(*size);
                released.push(item.resident.take());
                if needed == 0 {
                    break;
                }
            }
        }
        drop(pool);
        drop(released);
    }
    fn open_bank(
        &self,
        path: &Path,
        expected: Option<u64>,
        synth: bool,
    ) -> Result<Box<Engine>, String> {
        let link = links::lookup(path).map_err(|e| e.to_string())?;
        let source_path = link.as_ref().map_or(path, |r| r.source.as_path());
        let meta = fs::metadata(source_path).map_err(|e| e.to_string())?;
        let len = link.as_ref().map_or(meta.len(), |r| r.size);
        if !meta.is_file()
            || len > 512 * 1024 * 1024
            || expected.is_some_and(|n| n != len)
            || !path.extension().is_some_and(|x| {
                if synth {
                    ["nsmp", "nsmp3", "nsmp4"]
                        .iter()
                        .any(|e| x.eq_ignore_ascii_case(e))
                } else {
                    x.eq_ignore_ascii_case("npno")
                }
            })
        {
            return Err(format!("Invalid or incomplete sound {}", path.display()));
        }
        let key = FileKey {
            path: path.to_owned(),
            len,
            linked_crc: link.as_ref().map(|r| r.crc),
            modified: meta.modified().map_err(|e| e.to_string())?,
        };
        let source = {
            let mut pool = self.0.lock().unwrap_or_else(|e| e.into_inner());
            pool.retain(|item| item.live.strong_count() > 0);
            let source = pool
                .iter()
                .position(|r| r.key == key)
                .and_then(|i| pool.remove(i))
                .and_then(|item| item.live.upgrade())
                .unwrap_or_else(|| Arc::new(Source(OnceLock::new())));
            pool.push_front(Entry {
                key,
                live: Arc::downgrade(&source),
                resident: None,
            });
            source
        };
        // Concurrent loads of one piano share the work, but never hold the
        // pool lock during I/O, decoding, waiting or freeing old recordings.
        let (template, _) = source
            .0
            .get_or_init(|| {
                let file_len = len as usize;
                // Budget for compressed input, decoded samples and short-lived
                // allocations. Only the actual size check below can reject a load.
                let forecast = file_len.saturating_mul(6).saturating_add(512 << 20);
                self.trim_idle(forecast.saturating_sub(available_commit()));
                let min = file_len
                    .saturating_mul(if synth { 3 } else { 1 })
                    .saturating_add(HEADROOM);
                if min > available_commit() {
                    return Err(LOW_MEMORY.into());
                }
                let bytes = match &link {
                    Some(r) => r.read(),
                    None => self.2.read(path),
                }
                .map_err(|err| {
                    if err.kind() == std::io::ErrorKind::OutOfMemory {
                        LOW_MEMORY.to_owned()
                    } else {
                        err.to_string()
                    }
                })?;
                let oom = AtomicBool::default();
                let e = Box::new(
                    if synth {
                        Engine::load_synth_checked(&bytes, &oom)
                    } else {
                        Engine::load_checked(&bytes, &oom, |pcm| {
                            let need = pcm.saturating_add(HEADROOM);
                            self.trim_idle(need.saturating_sub(available_commit()));
                            if need > available_commit() {
                                oom.store(true, std::sync::atomic::Ordering::Relaxed);
                                return false;
                            }
                            true
                        })
                    }
                    .ok_or_else(|| {
                        if oom.into_inner() || available_commit() < HEADROOM {
                            LOW_MEMORY.to_owned()
                        } else {
                            format!("Decode failed {}", path.display())
                        }
                    })?,
                );
                let size = pcm_bytes(&e);
                Ok((e, size))
            })
            .as_ref()
            .map_err(Clone::clone)?;
        let mut e = template.clone();
        e.source = Some(source.clone());
        let mut dropped = Vec::new();
        let mut remaining = PCM_LIMIT;
        let mut pool = self.0.lock().unwrap_or_else(|e| e.into_inner());
        for item in pool.iter_mut() {
            if item.live.as_ptr() == Arc::as_ptr(&source) {
                item.resident = Some(source.clone());
            }
            if let Some(bank) = &item.resident {
                if let Some(Ok((_, size))) = bank.0.get() {
                    if *size <= remaining {
                        remaining -= size;
                    } else {
                        dropped.push(item.resident.take());
                    }
                }
            }
        }
        drop(pool);
        Ok(e)
    }
    fn resolve(
        &mut self,
        assets: &[Asset],
        id: u32,
        synth: bool,
        file: &mut PathBuf,
    ) -> Result<Box<Engine>, String> {
        let expected = if file.as_os_str().is_empty() {
            let a = assets
                .iter()
                .find(|a| {
                    a.id == id
                        && a.file
                            .extension()
                            .is_some_and(|x| x == if synth { "nsmp4" } else { "npno" })
                })
                .ok_or_else(|| format!("Missing sound {id:08x}"))?;
            *file = a.file.clone();
            Some(a.size)
        } else {
            None
        };
        self.open_bank(file, expected, synth)
    }
}

#[test]
fn cache_shares_pcm_not_voices_and_releases_last_template() {
    let path =
        fs::canonicalize("../../drawbar/crates/drawbar-format/tests/fixtures/demo/drawbar-tine.npno")
            .unwrap();
    let cache = Cache::default();
    let second = Cache::default();
    assert!(Arc::ptr_eq(&cache.0, &second.0));
    let (mut a, b) = std::thread::scope(|scope| {
        let worker = scope.spawn(|| cache.open_bank(&path, None, false).unwrap());
        let b = second.open_bank(&path, None, false).unwrap();
        (worker.join().unwrap(), b)
    });
    assert!(Arc::ptr_eq(
        a.source.as_ref().unwrap(),
        b.source.as_ref().unwrap()
    ));
    assert!(Arc::ptr_eq(&a.samples[0].data, &b.samples[0].data));
    a.event(60, 100);
    assert!(a.voices.iter().any(|v| v.held));
    assert!(!b.voices.iter().any(|v| v.held));
    assert!(second.open_bank(&path, Some(1), false).is_err());
    assert!(second.open_bank(&path, None, true).is_err());

    // Use a private pool to test lifetime independently of other parallel tests.
    let private = Cache(
        Arc::new(Pool::default()),
        Default::default(),
        Default::default(),
    );
    let bank = private.open_bank(&path, None, false).unwrap();
    let pcm = Arc::downgrade(&bank.samples[0].data);
    private.trim_idle(usize::MAX);
    drop(bank);
    assert!(pcm.upgrade().is_some());
    private.trim_idle(0);
    assert!(pcm.upgrade().is_some());
    private.trim_idle(1);
    assert!(pcm.upgrade().is_none());
    let retry = private.open_bank(&path, None, false).unwrap();
    let pcm = Arc::downgrade(&retry.samples[0].data);
    drop(retry);
    assert!(pcm.upgrade().is_some());
    drop(private);
    assert!(pcm.upgrade().is_none());
}

#[test]
fn cache_rejects_a_replaced_bank_and_allows_retry() {
    let bytes =
        include_bytes!("../../../drawbar/crates/drawbar-format/tests/fixtures/demo/drawbar-tine.npno");
    let path = std::env::temp_dir().join(format!("Ember-cache-test-{}.npno", std::process::id()));
    let cache = Cache::default();
    fs::File::create_new(&path).unwrap();
    fs::write(&path, bytes).unwrap();
    let first = cache.open_bank(&path, None, false).unwrap();
    let mut corrupt = bytes.to_vec();
    *corrupt.last_mut().unwrap() ^= 1;
    fs::write(&path, corrupt).unwrap();
    // Distinct timestamp even on a filesystem with coarse last-write precision.
    let file = fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000))
        .unwrap();
    drop(file);
    assert!(cache.open_bank(&path, None, false).is_err());
    fs::write(&path, bytes).unwrap();
    assert!(cache.open_bank(&path, None, false).is_ok());
    assert!(!first.samples.is_empty());
    fs::remove_file(&path).unwrap();
}

#[test]
#[ignore = "requires local artist and piano libraries"]
fn load_latency() {
    use std::time::Instant;
    let root = PathBuf::from(std::env::var("EMBER_LIBRARY").unwrap());
    let name = root.join("Piano Library/Grand Piano/P0005 - White Grand M 6.3.npno");
    let mut cache = Cache::default();
    if let Some(index) = std::env::var_os("EMBER_BANK_MIRROR") {
        cache.2 = BankMirror::open(Path::new(&index)).unwrap();
    }
    let start = Instant::now();
    let bytes = cache.2.read(&name).unwrap();
    let read = start.elapsed();
    let engine = Engine::load(&bytes).unwrap();
    let elapsed = start.elapsed();
    let pcm = engine
        .samples
        .iter()
        .map(|s| s.data.len() * 2)
        .sum::<usize>();
    println!("White Grand M: {elapsed:?} including {read:?} read ({pcm} bytes PCM)");
    drop(engine);
    drop(bytes);
    let programs = files();
    let mut last = None;
    for name in [
        "CelestialVoiceBC",
        "Analog Voyger BC",
        "VibraFlare BC",
        "Arp City BB",
        "Klynik LaWorship",
        "Arp City BB",
        "CelestialVoiceBC",
        "CelestialVoiceBC",
    ] {
        let path = programs
            .iter()
            .find(|f| f.file_stem().unwrap() == name)
            .unwrap();
        let start = Instant::now();
        let a = Artist::load(path, &mut cache).unwrap();
        let elapsed = start.elapsed();
        let mut visited = std::collections::HashSet::new();
        let pcm = a
            .banks
            .iter()
            .flatten()
            .flat_map(|e| &e.samples)
            .filter(|s| visited.insert(Arc::as_ptr(&s.data)))
            .map(|s| s.data.len() * 2)
            .sum::<usize>();
        println!("{name}: {elapsed:?} ({pcm} bytes PCM)");
        last = Some(a);
        std::hint::black_box(&last);
    }
    drop(last);
}
