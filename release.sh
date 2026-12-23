#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")"
if [[ -d .rustup/toolchains ]]; then export RUSTUP_HOME=$PWD/.rustup; fi
if [[ -d .cargo/registry ]]; then export CARGO_HOME=$PWD/.cargo; fi
# Rust embeds source locations in panic messages and other diagnostics.
# Map the checkout (including its optional local Cargo cache) to a neutral path.
remap="--remap-path-prefix=$PWD=/usr/src/thanatos-familiar"
export CARGO_ENCODED_RUSTFLAGS="$remap"
cargo build --release --locked --offline --target-dir target
python3 - <<'PY'
import gzip
import hashlib
import pathlib
import re
import tarfile

root = pathlib.Path.cwd()
version = re.search(r'^version = "([^"]+)"', (root / "Cargo.toml").read_text(), re.M)[1]
name = f"thanatos-familiar-v{version}-linux-x86_64"
binary = root / "target/release/thanatos-familiar"
binary_bytes = binary.read_bytes()
if str(root).encode() in binary_bytes or re.search(rb"/" + rb"home/[^/\s\x00]+/", binary_bytes):
    raise RuntimeError("Release binary contains a personal build path")
files = {
    "thanatos-familiar": root / "target/release/thanatos-familiar",
}
for path in [
    "install.sh", "uninstall.sh", "package.sh", "LICENSE", "Cargo.lock",
    "README.md", "README.ru.md", "CHANGELOG.md", "ROADMAP.md", "CONTRIBUTING.md",
    "THIRD_PARTY_NOTICES.md", "assets/DejaVu-LICENSE",
    "ARCHITECTURE.md", "MODULES.md", "ANIMATIONS.md", "COMPATIBILITY.md",
    "images/main-menu.webp", "images/compact-menu.webp",
    "images/main-menu-hover.webp", "images/oleg-animation.gif",
    "Oleg-album-art-previews/music-cover.png", "Oleg-album-art-previews/music-no-cover.png",
    "characters/oleg/polite.txt", "characters/oleg/sarcastic.txt",
    "characters/oleg/bold.txt", "characters/oleg/uncensored.txt",
    "previews/v024/after-dance-base.gif", "previews/v024/fall-asleep.gif",
    "previews/v024/sleep-pet.gif",
]:
    files[path] = root / path
for size in (16, 24, 32, 48, 64, 128, 256):
    path = f"assets/hicolor/{size}x{size}/apps/thanatos-familiar.png"
    files[path] = root / path
for file in (root / "licenses").rglob("*"):
    if file.is_file():
        files[file.relative_to(root).as_posix()] = file

dist = root / "dist"
dist.mkdir(exist_ok=True)
archive = dist / (name + ".tar.gz")
temporary = archive.with_suffix(".tmp")
with temporary.open("wb") as raw, gzip.GzipFile(filename="", fileobj=raw, mode="wb", mtime=0) as zipped:
    with tarfile.open(fileobj=zipped, mode="w", format=tarfile.GNU_FORMAT) as tar:
        for path, file in sorted(files.items()):
            if file.is_symlink() or not file.is_file():
                raise RuntimeError(f"Missing regular release file: {path}")
            info = tarfile.TarInfo(f"{name}/{path}")
            info.size = file.stat().st_size
            info.mode = 0o755 if path in ("thanatos-familiar", "install.sh", "uninstall.sh") else 0o644
            with file.open("rb") as stream:
                tar.addfile(info, stream)
temporary.replace(archive)
checksum = hashlib.sha256(archive.read_bytes()).hexdigest()
archive.with_name(archive.name + ".sha256").write_text(f"{checksum}  {archive.name}\n")
print(f"{archive.name}: {archive.stat().st_size} bytes, SHA-256 {checksum}")
PY
