# Compatibility and limitations

Compatibility claims are limited to observed environments and the specific isolated tests described below. The application is primarily developed and tested with COSMIC on Wayland.

## Verified environment

| Component | Evidence |
| --- | --- |
| Linux distribution | FurrOS, an Arch-based distribution. |
| Desktop and display protocol | COSMIC on Wayland, real desktop tests during earlier development. |
| Architecture | x86-64 Linux. |
| GPU integration | NVIDIA NVML path exercised on an NVIDIA GTX 1660; other GPU monitoring paths are not confirmed here. |
| Multiple outputs | Two-monitor target setup; movement and logical positioning tested, with additional controlled two-output Wayland simulations. |
| Small screens | Virtual-output checks at 1920×1080, 640×480 and 280×220 for v0.1.3 interface scaling. |

These observations do not constitute confirmation for GNOME, KDE Plasma, Sway, Hyprland, other Wayland compositors, X11, ARM, AMD/Intel GPU status integration or other distributions. They may have different protocol availability, focus policies or libraries.

The v0.1.4's dismissal and artwork checks used an isolated Wayland compositor and test MPRIS sources. An HTTPS artwork URL from a registered MPRIS player was also successfully loaded. The tests do not establish compatibility with other compositors, and every new dismissal case has not been exhaustively exercised in a live COSMIC session.

## Wayland protocols and monitor behavior

The main overlay uses wl_compositor v4, wl_shm, wl_seat, wl_subcompositor, wp_viewporter, xdg-output and wlr-layer-shell. Layer Shell is required for the desktop character. Panels use xdg-shell. Logical output dimensions and origins are used for positioning; Wayland retains normal window placement control for toplevel panels.

Fullscreen detection uses COSMIC Toplevel Info. The default scope is the character's monitor with an option for all outputs; output identification relies on the compositor reporting output association and names. The detector recognizes active fullscreen applications rather than classifying games. If the required protocol or association is unavailable, the corresponding automatic behavior cannot be guaranteed. Manual hiding, restoration and compact mode remain available.

On-demand Layer Shell keyboard interactivity requires version 4 or greater. Ordinary character graphics do not grab keyboard input; only an active menu requests on-demand keyboard interaction when available.

## External clicks and keyboard dismissal (v0.1.4)

Wayland does not provide an ordinary client with a global feed of button events delivered to other applications. The implementation relies on input delivered to its own surfaces, compositor-reported keyboard focus changes and Esc when the relevant surface has focus. It does not use a global hook, pointer grab, input replay or an invisible input-catching screen.

| Surface | Available dismissal |
| --- | --- |
| Main and compact menus | Esc and focus-loss dismissal after on-demand focus is granted, where supported. |
| Inbox, settings, system status, music and timer | Dismissal after an observable compositor focus change, Esc when focused, and existing explicit close actions. |
| Disk-name editor | Esc first cancels its existing edit; a further Esc can close the panel. |
| Notification bubbles | Existing explicit click-to-dismiss and expiry behavior; ordinary informational subsurfaces have no global outside-click access. |

If the compositor does not grant menu focus, or a click on another application's surface does not change focus, the application cannot detect that click. This is a known Wayland limitation: outside-click dismissal is best-effort and is not guaranteed for every click. A keyboard focus transition may also occur for reasons other than a mouse click.

## Runtime integrations

- **Session D-Bus and notifications:** passive notification reception requires BecomeMonitor permission. The normal COSMIC notification service remains responsible for system delivery. Lock-screen and DND awareness depend on available session interfaces. Reception is disabled by default; experimental behavior is limited by the ability to establish state.
- **MPRIS:** compatible players advertise metadata and capability properties. Playback and per-player volume controls are available only where supported. No Spotify-specific or other external music-service API integration is included.
- **PipeWire:** audio analysis depends on locating the selected player's playback stream. Ordinary dance can operate with rhythm analysis disabled.
- **CPU/GPU/disks:** available system interfaces determine metrics. NVIDIA NVML is optional and isolated in a temporary child process. Missing measurements are visibly marked unavailable. An uninterruptible kernel/driver stall is outside user-space timeout guarantees.
- **Disk names:** custom labels affect only the application's display, never filesystem or device labels.

## Artwork support (v0.1.4)

The selected player's mpris:artUrl is used for display-only artwork. Supported formats are static PNG, JPEG and WebP using optional system libraries. The allowed URI schemes are file, http and https. Unsafe paths, unsupported URI types, credentials in URLs, bounded-transfer failures, corrupt/oversized images and decoder absence retain the existing placeholder. Encoded data is limited to 4 MiB; dimensions to 4096 per side and 4,194,304 pixels.

Local-file access uses Linux openat2 with restrictions; systems without that interface fall back to the placeholder for local images. Network requests verify TLS and limit redirect protocols and transfer time. There is no artwork retrieval while the music panel is closed.

The loader retains at most four thumbnails while the panel is open and one recent thumbnail after closure. Compact/full hide clears the cache. After the first network request, libcurl and dependent libraries remain mapped. A memory investigation measured a residual RSS increase after network artwork: one run reached 13.51 MiB RSS / 5.51 MiB PSS after the first HTTP image and panel closure; a separate extended reproduction reached 17.76 MiB RSS / 9.69 MiB PSS. These are separate test sequences, not successive readings from one run. The investigation attributed the retained footprint mainly to mapped libraries and free-but-still-resident glibc arena pages; about 4.59 MiB in a worker-thread arena was free to the allocator while its pages remained resident. Ten repeated load/close cycles showed no monotonic accumulation. No forced trimming or library-unloading optimization has been applied.

## Deployment and localization

Regular user installation and XDG configuration are supported without root. The launcher and separate graphical instance support launch from the COSMIC menu. The installer checks required shared libraries and preserves existing settings and phrase files. The v0.1.4 source build additionally requires system development headers for the optional artwork bridges; missing runtime artwork libraries simply disable matching artwork sources.

Russian text is currently the implemented interface language. The embedded DejaVu glyph masks handle Cyrillic and many Unicode characters; unsupported symbols and complex emoji may receive visual substitutions. An English README is documentation, not evidence of interface localization.

This document describes v0.1.4.
