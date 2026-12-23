# Third-party notices

Project-owned material is licensed under [MIT](LICENSE), Copyright (c) 2026 Thanatos. Third-party material retains its original terms; these notices apply independently. The exact dependency versions are recorded in Cargo.lock. License texts from the local crate cache are included in `licenses/crates/` (including build and platform-specific crates).

| Crate and version | Declared license |
|---|---|
| bitflags-2.13.2 | MIT OR Apache-2.0 |
| cc-1.14.0 | MIT OR Apache-2.0 |
| dbus-0.9.12 | Apache-2.0/MIT |
| downcast-rs-1.2.1 | MIT/Apache-2.0 |
| errno-0.3.15 | MIT OR Apache-2.0 |
| find-msvc-tools-0.1.18 | MIT OR Apache-2.0 |
| libc-0.2.191 | MIT OR Apache-2.0 |
| libdbus-sys-0.2.7 | Apache-2.0/MIT |
| linux-raw-sys-0.12.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |
| memchr-2.8.4 | Unlicense OR MIT |
| pkg-config-0.3.34 | MIT OR Apache-2.0 |
| proc-macro2-1.0.107 | MIT OR Apache-2.0 |
| quick-xml-0.41.0 | MIT |
| quote-1.0.47 | MIT OR Apache-2.0 |
| rustix-1.1.6 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |
| shlex-2.0.1 | MIT OR Apache-2.0 |
| smallvec-1.16.6 | MIT OR Apache-2.0 |
| unicode-ident-1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| wayland-backend-0.3.17 | MIT |
| wayland-client-0.31.15 | MIT |
| wayland-protocols-0.32.13 | MIT |
| wayland-protocols-wlr-0.3.12 | MIT |
| wayland-scanner-0.31.11 | MIT |
| wayland-sys-0.31.11 | MIT |
| windows-link-0.2.1 | MIT OR Apache-2.0 |
| windows-sys-0.61.2 | MIT OR Apache-2.0 |

- Wayland protocol XML notices for the protocols used here are in `licenses/wayland-protocol-notices.txt`. The COSMIC toplevel subset in `protocols/cosmic-toplevel.xml` carries its permissive copyright notice, also reproduced in `licenses/cosmic-toplevel-notice.txt` for the binary archive.
- Embedded bitmap glyphs are derived from DejaVu Sans, including extended characters. See `assets/DejaVu-LICENSE`.
- The sprite and interface art are drawn programmatically, the compact Oleg portrait and animation previews are derived from that art, and audio cues are synthesized in the project code. These and the bundled default phrase tables are project-owned material under MIT. No external audio samples or sprite packs are bundled.
- The launcher icon set in `assets/hicolor/` is the approved AI-generated artwork supplied by Thanatos for v0.1.3. Seven original PNG variants are distributed; high-resolution masters are excluded from the runtime package.
- System libraries are dynamically linked and are not bundled: PipeWire (MIT/LGPL-2.1-or-later), D-Bus (AFL-2.1 or GPL-2.0-or-later), libxkbcommon (MIT), glibc (LGPL/GPL), and GCC runtime (GPL-3.0-or-later with GCC exception). Optional NVIDIA NVML is supplied by the installed driver; no NVIDIA library is redistributed. Optional album artwork uses system libcurl, libpng, libturbojpeg and libwebp through runtime loading; those libraries are not bundled. Verify distribution-specific terms if bundling any of these libraries in future.

- The Linux x86-64 release uses Rust 1.100.1 (commit 20ddd01716a87c0fcf06ae4752d85a4abc15bcdf). The Rust standard library is generally dual-licensed under MIT/Apache-2.0, with individual exceptions and third-party dependencies. The unchanged standard-library notices from this exact installed toolchain are included in [licenses/rust/COPYRIGHT-library.html](licenses/rust/COPYRIGHT-library.html) together with the corresponding toolchain MIT, Apache-2.0, BSD-2-Clause, Unicode-3.0 and LLVM-exception license texts. Additional copyright and license text is preserved in the original HTML.
