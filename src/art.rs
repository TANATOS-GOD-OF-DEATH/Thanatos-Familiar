use crate::music::Player;
use std::{
    collections::VecDeque,
    env,
    ffi::{CString, OsString},
    fs::{self, File},
    io::Read,
    os::{
        fd::{AsRawFd, FromRawFd, RawFd},
        unix::{
            ffi::{OsStrExt, OsStringExt},
            fs::MetadataExt,
            net::UnixStream,
        },
    },
    path::{Component, Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread::{self, JoinHandle},
};

pub const SIDE: usize = 86;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_URI: usize = 2048;
const CACHE_SIZE: usize = 4;
type Cover = Box<[u32]>;

extern "C" {
    fn tf_art_fetch(
        url: *const libc::c_char,
        data: *mut u8,
        capacity: usize,
        cancelled: extern "C" fn(*mut libc::c_void) -> libc::c_int,
        context: *mut libc::c_void,
    ) -> usize;
    fn tf_art_decode(data: *const u8, len: usize, output: *mut u32) -> libc::c_int;
}

pub fn supported_uri(uri: &str) -> bool {
    if uri.is_empty()
        || uri.len() > MAX_URI
        || uri.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return false;
    }
    if uri.starts_with("file://") {
        return file_path(uri).is_some();
    }
    let Some(rest) = uri
        .strip_prefix("https://")
        .or_else(|| uri.strip_prefix("http://"))
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    !authority.is_empty() && !authority.contains('@') && !authority.contains('\\')
}

fn file_path(uri: &str) -> Option<PathBuf> {
    let path = uri.strip_prefix("file://")?;
    let path = path
        .strip_prefix("localhost")
        .filter(|p| p.starts_with('/'))
        .unwrap_or(path);
    if !path.starts_with('/') || path.starts_with("//") || path.contains(['?', '#']) {
        return None;
    }
    let mut decoded = Vec::with_capacity(path.len());
    let mut bytes = path.bytes();
    while let Some(b) = bytes.next() {
        let b = if b == b'%' {
            let hi = (bytes.next()? as char).to_digit(16)?;
            let lo = (bytes.next()? as char).to_digit(16)?;
            (hi * 16 + lo) as u8
        } else {
            b
        };
        if b == 0 || b < 32 || b == 127 {
            return None;
        }
        decoded.push(b);
    }
    let path = PathBuf::from(OsString::from_vec(decoded));
    if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
        return None;
    }
    Some(path)
}

fn within(path: &Path, root: PathBuf) -> bool {
    root.is_absolute() && fs::canonicalize(root).is_ok_and(|r| path.starts_with(r))
}

fn system_path(path: &Path) -> bool {
    ["/proc", "/sys", "/dev", "/etc"]
        .iter()
        .any(|root| path.starts_with(root))
}

fn safe_path(path: &Path) -> bool {
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    let known_image = extension
        .as_deref()
        .is_some_and(|e| matches!(e, "png" | "jpg" | "jpeg" | "webp"));
    // Extensionless cache files are common; other extensions are not artwork.
    if extension.is_some() && !known_image {
        return false;
    }
    let home = env::var_os("HOME").map(PathBuf::from);
    let cache = env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(home.as_ref()?.join(".cache")));
    let data = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(home.as_ref()?.join(".local/share")));
    // Reject kernel/device paths even if an XDG variable points there.
    if system_path(path) {
        return false;
    }
    if [
        cache,
        data,
        env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from),
        Some(PathBuf::from("/tmp")),
        Some(PathBuf::from("/var/tmp")),
    ]
    .into_iter()
    .flatten()
    .any(|root| within(path, root))
    {
        return true;
    }
    if !known_image {
        return false;
    }
    if ["/usr/share", "/run/media", "/media", "/mnt"]
        .iter()
        .any(|root| path.starts_with(root))
    {
        return true;
    }
    home.and_then(|root| fs::canonicalize(root).ok())
        .and_then(|root| path.strip_prefix(root).ok())
        .is_some_and(|relative| {
            relative.components().all(|c| match c {
                Component::Normal(name) => !name.as_bytes().starts_with(b"."),
                _ => false,
            })
        })
}

fn local(uri: &str) -> Option<Vec<u8>> {
    let path = file_path(uri)?;
    if system_path(&path) {
        return None;
    }
    let canonical = fs::canonicalize(path).ok()?;
    if !safe_path(&canonical) {
        return None;
    }
    // Prevent symlink/magic-link substitution between resolution and opening.
    // On kernels without openat2 the local image is simply unavailable.
    #[repr(C)]
    struct OpenHow {
        flags: u64,
        mode: u64,
        resolve: u64,
    }
    let name = CString::new(canonical.as_os_str().as_bytes()).ok()?;
    let how = OpenHow {
        flags: (libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NONBLOCK | libc::O_NOCTTY) as u64,
        mode: 0,
        resolve: 0x02 | 0x04, // RESOLVE_NO_MAGICLINKS | RESOLVE_NO_SYMLINKS
    };
    let fd = unsafe {
        libc::syscall(
            libc::SYS_openat2,
            libc::AT_FDCWD,
            name.as_ptr(),
            &how,
            std::mem::size_of::<OpenHow>(),
        )
    };
    if fd < 0 {
        return None;
    }
    let mut file = unsafe { File::from_raw_fd(fd as RawFd) };
    let meta = file.metadata().ok()?;
    if !meta.is_file()
        || meta.len() == 0
        || meta.len() > MAX_BYTES as u64
        || (meta.uid() != unsafe { libc::geteuid() }
            && !(meta.uid() == 0 && canonical.starts_with("/usr/share")))
    {
        return None;
    }
    let mut header = [0; 12];
    file.read_exact(&mut header).ok()?;
    if !header.starts_with(b"\x89PNG\r\n\x1a\n")
        && !header.starts_with(b"\xff\xd8\xff")
        && !(header.starts_with(b"RIFF") && &header[8..] == b"WEBP")
    {
        return None;
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    bytes.extend_from_slice(&header);
    file.take((MAX_BYTES + 1 - header.len()) as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= MAX_BYTES).then_some(bytes)
}

extern "C" fn cancelled(context: *mut libc::c_void) -> libc::c_int {
    unsafe { &*context.cast::<AtomicBool>() }.load(Ordering::Relaxed) as libc::c_int
}

fn decode(data: &[u8]) -> Option<Cover> {
    if data.is_empty() || data.len() > MAX_BYTES {
        return None;
    }
    let mut pixels = vec![0; SIDE * SIDE].into_boxed_slice();
    (unsafe { tf_art_decode(data.as_ptr(), data.len(), pixels.as_mut_ptr()) } != 0)
        .then_some(pixels)
}

fn load(uri: &str, cancel: &AtomicBool) -> Option<Cover> {
    if cancel.load(Ordering::Relaxed) || !supported_uri(uri) {
        return None;
    }
    let bytes = if uri.starts_with("file://") {
        local(uri)?
    } else {
        let url = CString::new(uri).ok()?;
        let mut bytes = vec![0; MAX_BYTES];
        let len = unsafe {
            tf_art_fetch(
                url.as_ptr(),
                bytes.as_mut_ptr(),
                bytes.len(),
                cancelled,
                (cancel as *const AtomicBool).cast_mut().cast(),
            )
        };
        if len == 0 || len > bytes.len() {
            return None;
        }
        bytes.truncate(len);
        bytes
    };
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    decode(&bytes)
}

#[derive(Clone, PartialEq, Eq)]
struct Key {
    uri: String,
    player: String,
    album: String,
}
impl Key {
    fn from(p: &Player) -> Option<Self> {
        Some(Self {
            uri: p.art_url.as_ref()?.clone(),
            player: p.name.clone(),
            album: if p.album.is_empty() {
                p.title.clone()
            } else {
                p.album.clone()
            },
        })
    }
    fn matches(&self, p: &Player) -> bool {
        Some(&self.uri) == p.art_url.as_ref()
            && self.player == p.name
            && self.album.as_str()
                == if p.album.is_empty() {
                    p.title.as_str()
                } else {
                    p.album.as_str()
                }
    }
}

struct Job {
    key: Key,
    cancel: Arc<AtomicBool>,
    ready: UnixStream,
    thread: JoinHandle<Option<Cover>>,
}
impl Job {
    fn start(key: Key) -> Option<Self> {
        let (ready, signal) = UnixStream::pair().ok()?;
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let uri = key.uri.clone();
        let thread = thread::Builder::new()
            .name("oleg-art".into())
            .spawn(move || {
                let result = load(&uri, &flag);
                // EOF wakes the existing poll loop, even after the panel has closed.
                drop(signal);
                result
            })
            .ok()?;
        Some(Self {
            key,
            cancel,
            ready,
            thread,
        })
    }
}

#[derive(Default)]
pub struct Artwork {
    open: bool,
    wanted: Option<Key>,
    cache: VecDeque<(Key, Option<Cover>)>,
    job: Option<Job>,
    dirty: bool,
}
impl Artwork {
    pub fn fd(&self) -> RawFd {
        self.job.as_ref().map_or(-1, |job| job.ready.as_raw_fd())
    }

    pub fn reap(&mut self) {
        if self.job.as_ref().is_none_or(|j| !j.thread.is_finished()) {
            return;
        }
        let job = self.job.take().unwrap();
        let result = job.thread.join().ok().flatten();
        if !job.cancel.load(Ordering::Relaxed) && self.wanted.as_ref() == Some(&job.key) {
            self.remember(job.key, result);
            self.dirty = true;
        }
    }

    fn remember(&mut self, key: Key, cover: Option<Cover>) {
        if self.cache.len() == CACHE_SIZE {
            self.cache.pop_front();
        }
        self.cache.push_back((key, cover));
    }

    pub fn update(&mut self, open: bool, player: Option<&Player>) -> bool {
        let player = player.filter(|p| open && p.status != "Stopped" && p.art_url.is_some());
        if self.open && !open {
            // Keep at most the last displayed thumbnail (under 30 KiB) for a
            // quick reopen. All download/decode buffers and other entries go.
            let keep = self
                .cache
                .iter()
                .position(|(key, cover)| Some(key) == self.wanted.as_ref() && cover.is_some())
                .and_then(|i| self.cache.remove(i));
            self.cache.clear();
            if let Some(entry) = keep {
                self.cache.push_back(entry);
            }
        }
        self.open = open;
        let same = match (&self.wanted, player) {
            (None, None) => true,
            (Some(key), Some(p)) => key.matches(p),
            _ => false,
        };
        if !same {
            self.wanted = player.and_then(Key::from);
            if let Some(job) = &self.job {
                job.cancel.store(true, Ordering::Relaxed);
            }
            self.dirty = true;
        }
        self.reap();
        if let Some(key) = &self.wanted {
            if self.job.is_none() && !self.cache.iter().any(|(k, _)| k == key) {
                let key = key.clone();
                self.job = Job::start(key.clone());
                if self.job.is_none() {
                    self.remember(key, None);
                    self.dirty = true;
                }
            }
        }
        std::mem::take(&mut self.dirty)
    }

    pub fn discard(&mut self) -> bool {
        let changed = self.update(false, None);
        self.cache.clear();
        changed
    }

    pub fn current(&self) -> Option<&[u32]> {
        self.cache
            .iter()
            .find(|(k, _)| Some(k) == self.wanted.as_ref())?
            .1
            .as_deref()
    }
}
impl Drop for Artwork {
    fn drop(&mut self) {
        if let Some(job) = &self.job {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restricts_uri_and_local_paths() {
        for good in [
            "file:///tmp/cover%20one.png",
            "file://localhost/tmp/a.jpg",
            "https://example.test/cover.png",
            "http://127.0.0.1:8080/cover",
        ] {
            assert!(supported_uri(good), "{good}");
        }
        for bad in [
            "file://remote/tmp/a.png",
            "file:///tmp/%2e%2e/etc/a.png",
            "file:///tmp/a%00.png",
            "file:///tmp/a%2.png",
            "file:///tmp/a.png?x=1",
            "http://user:pass@example.test/a",
            "https://",
            "ftp://example.test/a",
            "data:image/png;base64,abc",
            "file:///tmp/a b.png",
        ] {
            assert!(!supported_uri(bad), "{bad}");
        }
        assert_eq!(
            file_path("file:///tmp/cover%20one.png").unwrap(),
            Path::new("/tmp/cover one.png")
        );
        assert!(!safe_path(Path::new("/proc/self/mem")));
        assert!(!safe_path(Path::new("/etc/passwd")));
        assert!(local("file:///dev/zero").is_none());
    }

    #[test]
    fn decodes_existing_rgba_png_and_rejects_bad_input() {
        let cover = decode(include_bytes!(
            "../assets/hicolor/32x32/apps/thanatos-familiar.png"
        ))
        .unwrap();
        assert_eq!(cover.len(), SIDE * SIDE);
        assert!(cover.iter().any(|p| p >> 24 != 0));
        assert!(decode(b"\x89PNG\r\n\x1a\ninvalid").is_none());
        assert!(decode(b"<svg xmlns='http://www.w3.org/2000/svg'/>").is_none());
        assert!(decode(&vec![0; MAX_BYTES + 1]).is_none());
    }

    #[test]
    fn bounded_cache_and_stop_do_not_reuse_wrong_album() {
        let mut art = Artwork::default();
        let mut p = Player::default();
        p.name = "test".into();
        p.album = "First".into();
        p.status = "Playing".into();
        p.art_url = Some("https://example.test/cover.png".into());
        let key = Key::from(&p).unwrap();
        art.remember(
            key.clone(),
            Some(vec![0xff123456; SIDE * SIDE].into_boxed_slice()),
        );
        assert!(art.update(true, Some(&p)));
        assert_eq!(art.current().unwrap()[0], 0xff123456);
        assert!(!art.update(true, Some(&p)));
        assert!(art.job.is_none());
        assert!(art.update(false, None));
        assert_eq!(art.cache.len(), 1);
        assert!(art.current().is_none());
        assert!(art.update(true, Some(&p)));
        assert!(art.current().is_some() && art.job.is_none());
        p.status = "Stopped".into();
        assert!(art.update(true, Some(&p)));
        assert!(art.current().is_none());
        p.status = "Playing".into();
        assert!(art.update(true, Some(&p)));
        assert!(art.current().is_some());
        assert!(!art.update(true, Some(&p)));
        // A reused URL on a different album is a different cache key.
        p.album = "Second".into();
        assert!(!key.matches(&p));
        for n in 0..CACHE_SIZE + 1 {
            let mut k = key.clone();
            k.album = n.to_string();
            art.remember(k, None);
        }
        assert_eq!(art.cache.len(), CACHE_SIZE);
        art.update(false, None);
        assert!(art.cache.is_empty() && art.current().is_none() && art.job.is_none());
    }
}
