use std::{
    env, fs,
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::SystemTime,
};

const LIMIT: u64 = 256 * 1024;
fn directory() -> Option<PathBuf> {
    env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
        .map(|p| p.join("thanatos-familiar"))
}
fn append(dir: &Path, line: &str) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let path = dir.join("events.log");
    if let Ok(m) = fs::symlink_metadata(&path) {
        if !m.is_file() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if m.len() + line.len() as u64 > LIMIT {
            fs::rename(&path, dir.join("events.log.1"))?;
        }
    }
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?
        .write_all(line.as_bytes())
}
// Only internal labels, numbers and source locations. Never format external payloads.
pub fn log(event: &str) {
    let Some(dir) = directory() else { return };
    let time = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let line = format!("{time} pid={} {event}\n", std::process::id());
    if append(&dir, &line).is_err() {
        eprintln!("Не удалось записать журнал Thanatos Familiar");
    }
}
pub fn install() {
    std::panic::set_hook(Box::new(|info| {
        if let Some(at) = info.location() {
            log(&format!("panic {}:{}", at.file(), at.line()));
        } else {
            log("panic");
        }
    }));
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotate() {
        let dir = env::temp_dir().join(format!("thanatos-log-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let line = "X".repeat(1024);
        for _ in 0..513 {
            append(&dir, &line).unwrap();
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        assert_eq!(fs::metadata(dir.join("events.log.1")).unwrap().len(), LIMIT);
        assert_eq!(fs::metadata(dir.join("events.log")).unwrap().len(), 1024);
        fs::remove_dir_all(dir).unwrap();
    }
}

// Only a terminal launch needs a new session. Run before opening any sockets
// or starting threads. The launcher exits and the single UI process remains.
pub fn independent_launch() -> io::Result<()> {
    unsafe {
        if libc::signal(libc::SIGHUP, libc::SIG_IGN) == libc::SIG_ERR {
            return Err(io::Error::last_os_error());
        }
        let terminal =
            (0..=2).any(|fd| libc::isatty(fd) == 1) || fs::File::open("/dev/tty").is_ok();
        if terminal && libc::daemon(0, 0) != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

// Deliver process termination requests through the same poll as Wayland.
// No filesystem operations from asynchronous signal handlers.
pub fn signals() -> io::Result<std::os::fd::OwnedFd> {
    use std::os::fd::FromRawFd;
    unsafe {
        let mut mask: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut mask);
        for sig in [libc::SIGTERM, libc::SIGINT] {
            libc::sigaddset(&mut mask, sig);
        }
        let fd = libc::signalfd(-1, &mask, libc::SFD_CLOEXEC | libc::SFD_NONBLOCK);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let file = std::os::fd::OwnedFd::from_raw_fd(fd);
        let err = libc::pthread_sigmask(libc::SIG_BLOCK, &mask, std::ptr::null_mut());
        if err != 0 {
            return Err(io::Error::from_raw_os_error(err));
        }
        Ok(file)
    }
}
