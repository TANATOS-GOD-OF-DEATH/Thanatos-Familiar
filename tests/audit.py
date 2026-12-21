"""Run after cargo build --release, as an ordinary Linux user."""
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile

project = Path(__file__).resolve().parents[1]
exe = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else project / "target/release/thanatos-familiar"

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    env = dict(os.environ, HOME=tmp, XDG_RUNTIME_DIR=tmp, XDG_CONFIG_HOME=tmp,
               XDG_STATE_HOME=tmp, XDG_DATA_HOME=str(root / "data"),
               WAYLAND_DISPLAY=str(root / "missing"),
               DBUS_SYSTEM_BUS_ADDRESS="unix:path=" + tmp + "/missing")
    env.pop("WAYLAND_SOCKET", None)

    def run(*args, **kw):
        return subprocess.run(args, cwd=project, env=env, capture_output=True, timeout=2, **kw)

    folder = root / "thanatos-familiar"
    folder.mkdir()
    (root / "data").mkdir()
    (root / "data" / folder.name).symlink_to(folder)
    words = folder / "characters/oleg"
    words.mkdir(parents=True)
    sentinel = words / "bold.txt"
    sentinel.write_text("test")
    result = run("./uninstall.sh", "--purge", input="УДАЛИТЬ\n".encode())
    assert result.returncode and sentinel.read_text() == "test"
    print("Purge refused a redirected directory")

    for name in ["settings.conf", "events.log"]:
        path = folder / name
        path.unlink(missing_ok=True)
        os.mkfifo(path)
        # With no compositor the program should fail promptly, never wait on a FIFO.
        result = run(exe)
        assert result.returncode == 1 and path.is_fifo()
        path.unlink()
        print(name, "passed")

    sock = root / "thanatos-familiar.sock"
    assert not sock.exists()
    with socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as receiver:
        receiver.bind(str(sock))
        # Cap the test on machines configured with exceptionally large queues.
        limit = int(Path("/proc/sys/net/unix/max_dgram_qlen").read_text())
        if limit > 4096:
            print("Queue test skipped (system limit above 4096)")
        else:
            for _ in range(limit + 2):
                with socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as sender:
                    sender.setblocking(False)
                    try:
                        sender.sendto(b"test", str(sock))
                    except BlockingIOError:
                        break
            result = run(exe, "--recall")
            assert result.returncode == 1 and "заполнена" in result.stderr.decode()
            print("Full control queue passed")
