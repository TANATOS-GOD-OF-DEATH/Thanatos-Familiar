use std::{
    ffi::{c_void, CStr},
    fs, io,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::process::CommandExt,
    },
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

const UNAVAILABLE: [u64; 4] = [u64::MAX; 4];
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(1);
const CLOSE_TIMEOUT: Duration = Duration::from_millis(40);

// NVML is optional. Keep its device handle only for the lifetime of this window.
type Handle = *mut c_void;
type Stop = unsafe extern "C" fn() -> i32;
struct Nvidia {
    lib: Handle,
    stop: Stop,
    device: Handle,
}
impl Drop for Nvidia {
    fn drop(&mut self) {
        unsafe {
            (self.stop)();
            libc::dlclose(self.lib);
        }
    }
}
impl Nvidia {
    fn open() -> Option<Self> {
        unsafe {
            let lib = libc::dlopen(
                c"libnvidia-ml.so.1".as_ptr(),
                libc::RTLD_NOW | libc::RTLD_LOCAL,
            );
            if lib.is_null() {
                return None;
            }
            let init = libc::dlsym(lib, c"nvmlInit_v2".as_ptr());
            let stop = libc::dlsym(lib, c"nvmlShutdown".as_ptr());
            let get = libc::dlsym(lib, c"nvmlDeviceGetHandleByIndex_v2".as_ptr());
            if init.is_null()
                || stop.is_null()
                || get.is_null()
                || std::mem::transmute::<Handle, Stop>(init)() != 0
            {
                libc::dlclose(lib);
                return None;
            }
            let mut gpu = Self {
                lib,
                stop: std::mem::transmute::<Handle, Stop>(stop),
                device: std::ptr::null_mut(),
            };
            let get =
                std::mem::transmute::<Handle, unsafe extern "C" fn(u32, *mut Handle) -> i32>(get);
            (get(0, &mut gpu.device) == 0).then_some(gpu)
        }
    }
    fn sample(&self) -> [u64; 4] {
        let mut result = [u64::MAX; 4];
        // C layouts: utilization {gpu, memory}, memory {total, free, used}.
        unsafe {
            let symbol = |name: &CStr| libc::dlsym(self.lib, name.as_ptr());
            let util = symbol(c"nvmlDeviceGetUtilizationRates");
            let temp = symbol(c"nvmlDeviceGetTemperature");
            let mem = symbol(c"nvmlDeviceGetMemoryInfo");
            let mut rates = [0u32; 2];
            let mut degrees = 0u32;
            let mut bytes = [0u64; 3];
            if !util.is_null()
                && std::mem::transmute::<Handle, unsafe extern "C" fn(Handle, *mut [u32; 2]) -> i32>(
                    util,
                )(self.device, &mut rates)
                    == 0
            {
                result[0] = rates[0].into();
            }
            if !temp.is_null()
                && std::mem::transmute::<Handle, unsafe extern "C" fn(Handle, u32, *mut u32) -> i32>(
                    temp,
                )(self.device, 0, &mut degrees)
                    == 0
            {
                result[1] = degrees.into();
            }
            if !mem.is_null()
                && std::mem::transmute::<Handle, unsafe extern "C" fn(Handle, *mut [u64; 3]) -> i32>(
                    mem,
                )(self.device, &mut bytes)
                    == 0
            {
                result[2] = bytes[2];
                result[3] = bytes[0];
            }
        }
        result
    }
}

// SEQPACKET preserves message boundaries and reports peer exit through poll,
// including between samples. No stream framing or periodic process polling.
struct PacketSocket(OwnedFd);

impl PacketSocket {
    fn pair() -> io::Result<(Self, OwnedFd)> {
        let mut fds = [-1; 2];
        if unsafe {
            libc::socketpair(
                libc::AF_UNIX,
                libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC,
                0,
                fds.as_mut_ptr(),
            )
        } != 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(unsafe {
            (
                Self(OwnedFd::from_raw_fd(fds[0])),
                OwnedFd::from_raw_fd(fds[1]),
            )
        })
    }

    fn send(&self, bytes: &[u8], nonblocking: bool) -> io::Result<usize> {
        let flags = libc::MSG_NOSIGNAL | if nonblocking { libc::MSG_DONTWAIT } else { 0 };
        let n = unsafe {
            libc::send(
                self.0.as_raw_fd(),
                bytes.as_ptr().cast(),
                bytes.len(),
                flags,
            )
        };
        if n < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(n as usize)
        }
    }

    fn recv(&self, bytes: &mut [u8], nonblocking: bool) -> io::Result<usize> {
        let flags = libc::MSG_TRUNC | if nonblocking { libc::MSG_DONTWAIT } else { 0 };
        let n = unsafe {
            libc::recv(
                self.0.as_raw_fd(),
                bytes.as_mut_ptr().cast(),
                bytes.len(),
                flags,
            )
        };
        if n < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(n as usize)
        }
    }
}

// One outstanding request and a fixed-size reply.
pub struct Worker {
    socket: PacketSocket,
    child: Option<Child>,
    pending: Option<Instant>,
}

fn has_nvidia() -> bool {
    fs::read_dir("/sys/bus/pci/devices")
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| {
            let path = entry.path();
            fs::read_to_string(path.join("vendor")).is_ok_and(|v| v.trim() == "0x10de")
                && fs::read_to_string(path.join("class")).is_ok_and(|v| v.starts_with("0x03"))
        })
}

impl Worker {
    pub fn start() -> Option<Self> {
        if !has_nvidia() {
            return None;
        }
        Self::spawn()
            .map_err(|_| crate::diagnostics::log("GPU worker start failed"))
            .ok()
    }

    fn spawn() -> io::Result<Self> {
        let (socket, peer) = PacketSocket::pair()?;
        let parent = std::process::id() as libc::pid_t;
        let mut command = Command::new("/proc/self/exe");
        command
            .arg("--gpu-worker")
            .stdin(Stdio::from(peer))
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // Set the death signal before exec, and close the fork/prctl race.
        unsafe {
            command.pre_exec(move || {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) < 0 {
                    return Err(io::Error::last_os_error());
                }
                if libc::getppid() != parent {
                    return Err(io::ErrorKind::BrokenPipe.into());
                }
                Ok(())
            });
        }
        let child = command.spawn()?;
        Ok(Self {
            socket,
            child: Some(child),
            pending: None,
        })
    }

    pub fn fd(&self) -> i32 {
        if self.child.is_some() {
            self.socket.0.as_raw_fd()
        } else {
            -1
        }
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.pending
    }

    pub fn request(&mut self, now: Instant) {
        if self.child.is_none() || self.pending.is_some() {
            return;
        }
        // A send error is handled in receive at the deadline, too.
        self.pending = Some(now + RESPONSE_TIMEOUT);
        let _ = self.socket.send(b"r", true);
    }

    pub fn receive(&mut self, now: Instant) -> Option<[u64; 4]> {
        self.child.as_ref()?;
        let mut packet = [0; 33];
        match self.socket.recv(&mut packet, true) {
            Ok(32) if self.pending.is_some() => {
                self.pending = None;
                let sample = std::array::from_fn(|i| {
                    u64::from_ne_bytes(packet[i * 8..i * 8 + 8].try_into().unwrap())
                });
                if sample == UNAVAILABLE {
                    self.stop();
                    crate::diagnostics::log("GPU unavailable");
                }
                Some(sample)
            }
            Err(e)
                if e.kind() == io::ErrorKind::WouldBlock
                    && self.pending.is_none_or(|deadline| now < deadline) =>
            {
                None
            }
            _ => {
                self.stop();
                crate::diagnostics::log("GPU worker response failed");
                Some(UNAVAILABLE)
            }
        }
    }

    fn stop(&mut self) {
        self.pending = None;
        let Some(mut child) = self.child.take() else {
            return;
        };
        let _ = self.socket.send(b"q", true);
        let deadline = Instant::now() + CLOSE_TIMEOUT;
        loop {
            match child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(2))
                }
                _ => break,
            }
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop();
    }
}

// No GUI, session initialization, or singleton socket in this entry point.
pub fn run() -> io::Result<()> {
    // Refuse ordinary shell stdin before loading any GPU libraries.
    let mut ty: libc::c_int = 0;
    let mut size = std::mem::size_of_val(&ty) as libc::socklen_t;
    if unsafe {
        libc::getsockopt(
            0,
            libc::SOL_SOCKET,
            libc::SO_TYPE,
            (&mut ty as *mut libc::c_int).cast(),
            &mut size,
        )
    } != 0
        || ty != libc::SOCK_SEQPACKET
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let socket = PacketSocket(unsafe { OwnedFd::from_raw_fd(0) });
    let mut gpu = None;
    let mut request = [0; 2];
    loop {
        match socket.recv(&mut request, false)? {
            1 if request[0] == b'r' => {
                if gpu.is_none() {
                    gpu = Nvidia::open();
                }
                let sample = gpu.as_ref().map_or(UNAVAILABLE, Nvidia::sample);
                let mut packet = [0; 32];
                for (slot, n) in packet.chunks_exact_mut(8).zip(sample) {
                    slot.copy_from_slice(&n.to_ne_bytes());
                }
                socket.send(&packet, false)?;
                if sample == UNAVAILABLE {
                    return Ok(());
                }
            }
            _ => return Ok(()),
        }
    }
}

#[test]
fn packet_socket_reports_peer_exit_between_requests() {
    let (parent, peer) = PacketSocket::pair().unwrap();
    let mut poll = libc::pollfd {
        fd: parent.0.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    assert_eq!(unsafe { libc::poll(&mut poll, 1, 0) }, 0);
    drop(peer);
    assert_eq!(unsafe { libc::poll(&mut poll, 1, 100) }, 1);
    assert_ne!(poll.revents & libc::POLLHUP, 0);
    assert_eq!(parent.recv(&mut [0; 33], true).unwrap(), 0);
}

#[test]
fn packet_socket_preserves_message_boundaries_and_detects_oversize() {
    let (parent, peer) = PacketSocket::pair().unwrap();
    let peer = PacketSocket(peer);
    peer.send(&[1; 32], false).unwrap();
    peer.send(&[2; 34], false).unwrap();
    let mut buffer = [0; 33];
    assert_eq!(parent.recv(&mut buffer, true).unwrap(), 32);
    assert_eq!(parent.recv(&mut buffer, true).unwrap(), 34);
}
