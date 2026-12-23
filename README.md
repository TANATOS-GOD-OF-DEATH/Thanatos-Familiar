# Thanatos Familiar — Oleg, Death's Intern

[Русская версия](README.ru.md) · [Changelog](CHANGELOG.md)

Thanatos Familiar is a lightweight native Linux desktop companion written in Rust. Oleg is a small, levitating pixel-art reaper with an adjustable sense of humor.

> **Version:** v0.1.4. See [CHANGELOG.md](CHANGELOG.md) for the history of earlier milestones.

## Screenshots and animation

| Main menu | Compact menu |
| --- | --- |
| ![Oleg's main menu](images/main-menu.webp) | ![Oleg's compact menu](images/compact-menu.webp) |

![Oleg's main menu with a contextual hover reply](images/main-menu-hover.webp)

Oleg's animated sprite:

![Oleg animation preview](images/oleg-animation.gif)

| Music panel with artwork | Music panel without artwork |
| --- | --- |
| ![Music panel with cover](Oleg-album-art-previews/music-cover.png) | ![Music panel without cover](Oleg-album-art-previews/music-no-cover.png) |

## Features

- Transparent animated desktop character with pixel-perfect integer scaling, mouse dragging, wheel resizing, gestures, sleep and autonomous levitation.
- RAM and swap warnings, a countdown timer, event sounds and an on-demand system status panel.
- Optional passive system notifications and an in-memory inbox with New and Archive tabs, unread indicator, search, application filters and record removal.
- MPRIS playback controls and per-player volume controls where supported; music-triggered dancing and optional PipeWire rhythm analysis.
- Compact mode, manual hiding and optional automatic fullscreen behavior scoped to Oleg's monitor or all monitors.
- Nine settings categories, customizable Russian phrases, saved placement and optional XDG autostart.
- In the v0.1.4 update: album artwork in the existing music panel and more consistent panel dismissal when Wayland reports a relevant focus change.

## System requirements and tested environment

The application currently targets Linux x86-64 on Wayland. The primary development and real-desktop test environment is FurrOS with the COSMIC desktop. Two-monitor placement and interaction have also been exercised in controlled Wayland tests.

The current graphics backend uses Wayland facilities including `wl_compositor`, `wl_shm`, `wl_seat`, `wl_subcompositor`, `wp_viewporter`, `xdg-output`, `wlr-layer-shell` and `xdg-shell`. The desktop character requires Layer Shell. Per-monitor fullscreen detection depends on the COSMIC Toplevel Info protocol and output identification.

Runtime integrations use system D-Bus, PipeWire and xkbcommon libraries. NVIDIA NVML support is optional. The v0.1.4 artwork bridge uses optional system libraries for HTTP(S) retrieval and PNG, JPEG and WebP decoding.

Other desktop environments and Wayland compositors have not been verified. X11 is not supported by the current Wayland-based display backend. See [COMPATIBILITY.md](COMPATIBILITY.md) before trying a different environment.

## Installation, update and removal

Download and extract the Linux x86-64 release archive. From the extracted directory, run the installer as a regular user:

```bash
./install.sh
```

The installer updates an existing installation, checks required runtime libraries and preserves existing settings and customized phrase files. The executable is installed under `~/.local/bin`; the desktop entry and icons are installed in the user's XDG data directory. Start Thanatos Familiar from the desktop application menu.

An already-running instance continues using the binary with which it was started. Exit Oleg and launch it again to use an updated binary.

To build from source, the project requires Rust 1.89 or later, Cargo, a C compiler, `ar`, `pkg-config` and development headers for PipeWire, D-Bus and xkbcommon. The v0.1.4 artwork bridge additionally requires development headers for libcurl, libpng, libturbojpeg and libwebp. With the required dependencies and Cargo cache available:

```bash
cargo fetch --locked
cargo build --release --locked --offline
./install.sh
```

To uninstall, exit Oleg and run `./uninstall.sh` from the extracted release archive or source directory. Normal removal keeps settings and customized phrases. The `--purge` option requests removal of supported user data and requires confirmation.

To create the release archive and SHA-256 checksum, run `./release.sh` (Python 3 required).

## Usage and command-line controls

Right-click Oleg to open the context menu. It provides access to the inbox, music, system status, timer, settings and visibility controls. Left-clicking the compact portrait expands Oleg. Dragging the character changes its home position.

The installed executable supports these commands:

```bash
~/.local/bin/thanatos-familiar
~/.local/bin/thanatos-familiar --recall
~/.local/bin/thanatos-familiar --game-on
~/.local/bin/thanatos-familiar --game-off
~/.local/bin/thanatos-familiar --auto-on
~/.local/bin/thanatos-familiar --auto-off
```

`--recall` moves Oleg toward the center of an available monitor. `--game-on` requests manual hiding; `--game-off` releases manual hiding. `--auto-on` enables automatic fullscreen behavior; `--auto-off` disables it. The exact automatic behavior and monitor scope can also be configured in the settings. A repeated launch communicates with the existing instance rather than starting a second one.

## Settings, user data and privacy

The settings window covers appearance, behavior, character, memory monitoring, notifications, sounds, music, game mode and application settings. Changes are applied immediately and stored locally using XDG directories. Notification reception and autostart are disabled by default.

Customizable UTF-8 phrase files are stored under the application's XDG data directory in `characters/oleg`. The format is `event=phrase`; event keys may repeat. The Character settings provide a reload action. Missing or invalid custom phrase sets fall back to built-in phrases.

The notification monitor is passive and does not replace the desktop notification service. The delivery queue and notification history are bounded and held in memory. Notification text and music metadata are not written to the diagnostic log or saved as persistent history. A bounded diagnostic log records lifecycle events and significant errors. Audio analysis uses the selected playback stream; it does not monitor the microphone. Album artwork is requested from the selected MPRIS player's `mpris:artUrl` only while the music panel is open.

## Known limitations

- The application interface and built-in phrases are currently in Russian. English documentation does not mean that the application UI is localized.
- Wayland does not provide ordinary clients with a global feed of clicks delivered to other applications. Panels can dismiss when the compositor reports a relevant focus change, and by `Esc` when keyboard focus is available. A click on another application's surface that does not change focus cannot be detected reliably.
- Fullscreen detection uses COSMIC-specific Toplevel Info. Other compositors may not provide this protocol or equivalent output association, so automatic fullscreen behavior may be unavailable.
- GPU metrics depend on available kernel interfaces and drivers. NVIDIA monitoring is optional and uses a temporary worker process. A driver or kernel operation stuck in an uninterruptible state cannot be forcibly stopped by a user-space timeout.
- The v0.1.4 artwork support covers static PNG, JPEG and WebP images from permitted local-file and HTTP(S) sources. Unsupported, unsafe, oversized, damaged or unavailable images leave the existing placeholder visible.
- GNOME, KDE Plasma, Sway, Hyprland, Niri, X11, ARM and non-NVIDIA GPU monitoring have not been validated as supported configurations.

## Performance and memory notes

Performance figures are measurements from specific builds and test conditions, not universal guarantees.

| Build and condition | RSS | PSS |
| --- | ---: | ---: |
| v0.1.2, normal operation on COSMIC at 128 px / 12 FPS, 15 s | 5.61 MiB | 2.17 MiB |
| v0.1.4 development build, isolated Wayland, before network artwork | 5.65 MiB | 2.20 MiB |
| Same process after first HTTP artwork load and panel closure | 13.51 MiB | 5.51 MiB |
| Separate extended reproduction after multiple artwork requests and closure | 17.76 MiB | 9.69 MiB |

The two post-network measurements come from separate test sequences and should not be treated as one continuous run. The memory investigation attributed the retained footprint mainly to newly mapped shared libraries and free-but-still-resident glibc allocator pages. About 4.59 MiB in a worker-thread arena was reported as free to the allocator while its pages remained resident. Ten repeated load/close cycles showed no monotonic memory growth; this is evidence from a bounded test, not a universal leak-free guarantee. No additional memory-reclamation optimization has been applied.

## Documentation and license

- [Architecture](ARCHITECTURE.md)
- [Modules](MODULES.md)
- [Animations](ANIMATIONS.md)
- [Compatibility](COMPATIBILITY.md)
- [Changelog](CHANGELOG.md)
- [Roadmap](ROADMAP.md)
- [Contributing](CONTRIBUTING.md)

Project-owned components are licensed under the MIT License, Copyright (c) 2026 Thanatos. Third-party components retain their own license terms; see `LICENSE`, `THIRD_PARTY_NOTICES.md` and the accompanying license files in the source repository.
