# Thanatos Familiar — Oleg, the death intern

[Русская версия](README.ru.md) · [Changelog](CHANGELOG.md) · [Roadmap](ROADMAP.md)

Thanatos Familiar is a lightweight, native Linux desktop companion written in Rust. Oleg, its first character, is a levitating pixel-art reaper with a sharp sense of humor.

![Oleg dancing](previews/v024/after-dance-base.gif) ![Oleg falling asleep](previews/v024/fall-asleep.gif) ![Sleeping Oleg reacts to petting](previews/v024/sleep-pet.gif)

## Features

- Transparent, click-through animated character, mouse dragging, gestures, sleep, wandering and multiple monitors.
- Memory and swap warnings, a countdown timer, system status panel and optional sound.
- Optional passive notification mirroring and an in-memory inbox with separate New and Archive tabs, search, application filter and read tracking.
- MPRIS music control and optional PipeWire rhythm analysis.
- Compact icon mode and automatic fullscreen behavior scoped to Oleg's monitor by default, with an all-monitor option.
- Local settings, customizable Russian phrases, optional XDG autostart and a lightweight native settings window.

## Requirements

Confirmed on FurrOS (Arch-based), COSMIC Wayland, Linux x86-64, a Ryzen 5 2600 and NVIDIA GTX 1660. Other desktops are unverified.

Wayland requirements include wl_compositor v4, wl_shm, wl_seat, wl_subcompositor, wp_viewporter, xdg-output, wlr-layer-shell and xdg-shell. Automatic fullscreen behavior uses COSMIC Toplevel Info and wl_output v4 for per-monitor matching. No window polling. The optional notification monitor requires session D-Bus BecomeMonitor permission and logind; DND integration is COSMIC-specific.

Runtime libraries include libpipewire-0.3, libdbus-1, libxkbcommon, glibc and GCC runtime. NVIDIA NVML is optional and loaded by a temporary worker only while the system status panel is open. No Electron, browser, game engine, or root access.

## Install and update

From a locally supplied Linux x86-64 release archive, extract it and run:

```bash
./install.sh
```

For a source checkout, use Rust 1.89 or later, Cargo, a C compiler, ar, pkg-config and PipeWire, D-Bus and xkbcommon development files. Fetch dependencies once if the Cargo cache is empty.

```bash
cargo fetch --locked
cargo build --release --locked --offline
./install.sh
```

The same installer updates an existing installation, preserves user preferences and custom phrase files, and checks required shared libraries. It installs the binary to ~/.local/bin/thanatos-familiar and a launcher in the XDG data directory. Run from the COSMIC application menu or invoke the binary directly. A running old version will continue until you exit and relaunch it.

## CLI

```bash
~/.local/bin/thanatos-familiar
~/.local/bin/thanatos-familiar --recall
~/.local/bin/thanatos-familiar --game-on
~/.local/bin/thanatos-familiar --game-off
~/.local/bin/thanatos-familiar --auto-on
~/.local/bin/thanatos-familiar --auto-off
```

Recall restores Oleg near the center of an available monitor. Game-on hides him manually, game-off restores him. Auto-on selects automatic hiding and auto-off disables automatic changes. Settings offer a compact-icon behavior and monitor scope.

Exit Oleg and run `./uninstall.sh` from the archive or checkout. It removes owned installed files, retaining settings and custom phrases by default. `./uninstall.sh --purge` requests explicit confirmation to remove supported user data.

## Custom phrases and privacy

Edit the four UTF-8 files in `${XDG_DATA_HOME:-$HOME/.local/share}/thanatos-familiar/characters/oleg/`. Each line uses `event=phrase`, with multiple lines per event. See the bundled defaults and Russian README for categories and length limits. Reload phrases in settings. Invalid files fall back to embedded defaults.

Notification reception is off by default. Existing COSMIC notifications remain intact. The passive listener stores at most 20 queued notifications and a configurable history of up to 500 records in RAM. Notifications are plain text, and session lock and DND are respected when available. Notification content and music metadata are not logged or stored on disk. Settings and bounded diagnostics use XDG directories. Audio rhythm analysis targets the selected playback stream. No microphone access or telemetry is required.

## Limitations

The interface and character phrases are Russian. Unicode rendering uses embedded DejaVu glyphs with partial emoji coverage. External clicks cannot be intercepted or reliably observed under Wayland; the archive closes on loss of keyboard focus or Escape. If a fullscreen window's output cannot be mapped, monitor-scoped behavior leaves Oleg visible. Automatic hiding identifies active fullscreen windows, including non-game applications.

GPU metrics may be unavailable on unsupported drivers. The worker has a bounded response deadline and is reaped on exit; a kernel-level uninterruptible driver stall is outside the application's control.

## Measured performance

On the above hardware at 128 px and 12 FPS, v0.1.1 used 5.56 MiB RSS before the system panel, 5.94 MiB after 50 open/close cycles, and 37.77 MiB combined RSS (28.85 MiB PSS) with the NVIDIA worker and panel open. Combined CPU was 0.04911% of 12 logical CPUs over 20 seconds. These are historical measured v0.1.1 results. See the changelog for the v0.1.2 comparison.

## License and development status

Project-owned source code, artwork (including the icon and animation previews), synthesized sounds, default phrases and documentation are provided under the [MIT License](LICENSE). Copyright (c) 2026 Thanatos. Third-party components retain their original license terms, including the embedded fonts, generated Wayland protocol bindings, dependencies and Rust standard library. See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). Publication of this local release remains subject to separate approval. See [CONTRIBUTING.md](CONTRIBUTING.md).
