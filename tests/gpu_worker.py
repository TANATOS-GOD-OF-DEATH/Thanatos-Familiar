"""Release GPU protocol tests, without a desktop session.

Run as a normal user after building the release executable. The missing-driver
simulation uses a temporary library and never changes the installed driver.
"""
import os
from pathlib import Path
import socket
import statistics
import struct
import subprocess
import sys
import tempfile
import time

binary = Path(sys.argv[1] if len(sys.argv) > 1 else "target/release/thanatos-familiar").resolve()
unavailable = (2**64 - 1,) * 4

def fds():
    return len(list(Path("/proc/self/fd").iterdir()))

def session(env, count):
    parent, endpoint = socket.socketpair(socket.AF_UNIX, socket.SOCK_SEQPACKET)
    with parent, endpoint:
        parent.settimeout(3)
        start = time.monotonic()
        child = subprocess.Popen([binary, "--gpu-worker"], stdin=endpoint,
                                 stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, env=env)
        endpoint.close()
        times = []
        values = None
        try:
            for i in range(count):
                t = start if i == 0 else time.monotonic()
                parent.send(b"r")
                data = parent.recv(33)
                assert len(data) == 32
                times.append(1000 * (time.monotonic() - t))
                values = struct.unpack("=4Q", data)
                if values == unavailable:
                    break
            if values != unavailable:
                parent.send(b"q")
            assert child.wait(timeout=3) == 0
            assert not Path(f"/proc/{child.pid}").exists()
            return values, times
        finally:
            if child.poll() is None:
                child.kill()
                child.wait()
            child.stderr.close()

with tempfile.TemporaryDirectory(prefix="thanatos-gpu-test-") as directory:
    env = dict(os.environ, XDG_RUNTIME_DIR=directory, XDG_CONFIG_HOME=directory,
               XDG_STATE_HOME=directory, WAYLAND_DISPLAY="/nonexistent")
    env.pop("WAYLAND_SOCKET", None)
    baseline = fds()
    starts, queries = [], []
    for _ in range(50):
        values, times = session(env, 3)
        if values == unavailable:
            print("NVIDIA unavailable; skipping hardware series")
            break
        assert values[0] <= 100 and values[2] <= values[3]
        starts.append(times[0])
        queries.extend(times[1:])
        assert fds() == baseline
    if len(starts) == 50:
        print("50 worker sessions, FD", baseline, fds(),
              "startup ms mean/max", statistics.mean(starts), max(starts),
              "query ms mean/max", statistics.mean(queries), max(queries))

    # Substitute a tiny library with the expected name and a failing NVML init.
    fixture = Path(directory) / "missing.c"
    fixture.write_text("int nvmlInit_v2(void) {return 1;}\n"
                       "int nvmlShutdown(void) {return 0;}\n"
                       "int nvmlDeviceGetHandleByIndex_v2(unsigned i, void **p) {return 1;}\n")
    subprocess.run(["cc", "-shared", "-fPIC", str(fixture), "-o",
                    str(Path(directory) / "libnvidia-ml.so.1")], check=True)
    env["LD_LIBRARY_PATH"] = directory
    assert session(env, 1)[0] == unavailable
    assert fds() == baseline
    assert not (Path(directory) / "thanatos-familiar.sock").exists()
    assert subprocess.run([binary, "--gpu-worker"], stdin=subprocess.DEVNULL,
                          env=env, capture_output=True, timeout=2).returncode != 0
    print("Unavailable driver and invalid transport passed")
