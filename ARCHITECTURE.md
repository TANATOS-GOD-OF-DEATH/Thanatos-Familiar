# Architecture

This document describes the source tree prepared for the v0.1.4 release. Album artwork and generalized panel dismissal are included in v0.1.4.

## Process and event lifecycle

Thanatos Familiar is a native Rust application with manually rendered ARGB graphics. It has no Electron, web view, game engine or permanently running companion service.

The entry point in main.rs handles internal GPU-worker mode and CLI commands before normal graphical initialization. The regular entry point creates one Control instance, using a local Unix datagram socket for communication and a lock for safe startup. A second launch sends a request to the existing instance. The launcher may detach from a terminal; the actual graphical process stays independent.

The visible loop creates a Wayland connection, discovers outputs and creates the surfaces needed on each output. Control owns long-lived settings, IPC, integrations, timers and event descriptors. Poll-based waiting integrates Wayland, D-Bus, audio events, the command socket, signal handling, GPU replies and artwork completion. A future deadline is chosen from active timed work. No global pointer polling is used.

A full hide drops the graphical connection, stops animations, audio analysis and memory monitoring, and waits for events. The countdown timer survives hiding. Optional notification collection can continue event-driven according to settings. Restoring reconnects graphics and checks current memory state. The compact mode keeps a static icon, memory checking, timer and configured notifications, while it pauses animations, wandering, the sleep cycle and audio analysis.

## Graphics and interaction

Layer Shell supplies the desktop overlay on each output. The character is drawn into a shared-memory ARGB buffer, with three reusable frame buffers used to avoid writing while the compositor owns a buffer. Input regions follow visible pixel runs; transparent areas remain available to other applications. Output bounds, logical coordinates and monitor names are used for placement. Manual drag can cross outputs; self-directed movement remains within its home output.

The character is generated from a 32 × 36 pixel logical sprite canvas. Integer scaling preserves pixel edges. The compact portrait is a separate procedural circular image. The installed launcher icon is a distinct, approved seven-size PNG set.

Context menus are drawn from common row descriptors for geometry, drawing and hit testing. Hover changes select an existing fold or exit phrase once per entry into its row. No menu animation timer is introduced. Menus are reduced to fit unusually small outputs.

The settings, inbox, timer, music and system status panels are xdg-toplevel windows. Canvas primitives draw their text, controls and hit regions. A viewport adapts the logical panel dimensions to small outputs. Notification bubbles and the unread envelope are separate subsurfaces.

The v0.1.4 uses compositor-managed keyboard focus for Esc and focus-loss dismissal. Layer Shell menus request on-demand focus only while active, where supported. When an outside interaction causes an observable focus transition, the active panel closes and the other application receives its own input normally. A click on a foreign surface that does not cause a compositor-reported focus transition is unobservable to this client. No global input hook or input grab is added.

## Behavior and scheduling

Behavior is a finite state machine with Idle, Sitting, Sleeping, Dragging and Dancing. Pose generation combines the state, animation frame and bounded transient gestures. The redraw loop compares image buffers; unchanged poses need no new buffer submission. Sleep settles into a still pose; the compact icon does not need ongoing animation. Periodic system work uses configured deadlines rather than busy waiting.

Walking uses a stored home position, a bounded random destination and eased interpolation. Mouse interaction, important events and visibility transitions interrupt or suspend wandering.

## System integrations

Memory monitoring reads /proc/meminfo at the configured interval using MemAvailable and SwapFree. RAM and swap have independent threshold tracking, hysteresis and alert rules. The system status panel opens additional metrics only while present. It samples CPU, RAM, swap, disk and application data with available kernel interfaces. NVIDIA data is obtained by the same binary in internal --gpu-worker mode; the main process communicates over a bounded asynchronous channel. A response timeout and child-process cleanup protect the interface from driver errors.

The notification integration uses a dedicated passive D-Bus connection, with BecomeMonitor where allowed. It receives Notify calls without claiming the desktop service name. Queue, in-memory history and alert priority are separated from presentation. Logind and available DND information control delivery. The history contains a bounded number of plain-text records; it is not a permanent archive.

MPRIS uses session D-Bus owner and property signals for player discovery and updates. Playback and volume action availability derive from advertised capabilities. PipeWire analysis opens only when required for visible music-related animation, using the selected playback stream. Analysis data changes dance accents without resetting the base animation. Event sound playback is short-lived and follows category and volume preferences.

## Album artwork (v0.1.4)

MPRIS metadata supplies mpris:artUrl. The panel requests an image only when visible with an applicable player. One temporary cancellable worker thread performs file or network reading and decoding. A Unix socket pair signals completion to the existing poll loop. Selection changes cancel obsolete work, and the final thumbnail is keyed to the current player, URL and album identity.

The C bridge dynamically loads optional system networking and image libraries. Sources are bounded to supported file and HTTP(S) URIs; local paths and regular-file access are restricted. Network transfers have limits and timeouts, including redirect-protocol restrictions and TLS validation. Encoded data is limited to 4 MiB; decoded dimensions are bounded to 4096 per side and 4,194,304 pixels. PNG, JPEG and WebP are supported. Images are rendered into an aspect-preserving 86 × 86 thumbnail. The placeholder stays available on failure.

At most four thumbnails are cached while the panel is open; at most the last displayed thumbnail is retained after closure. Compact/full hide discards the cache. Temporary transfer data and worker resources are released. libcurl and dependent libraries remain mapped after the first network request rather than being forcibly unloaded while resolver-related work may still exist. A memory investigation attributed the retained RSS mainly to newly mapped libraries and free-but-still-resident glibc allocator pages. In one reproduction, 23 newly mapped libraries accounted for about 6.16 MiB RSS (1.77 MiB PSS); the wider memory breakdown also included anonymous mappings, heap and stack. About 4.59 MiB in a worker-thread arena was reported free to the allocator while its pages remained resident. Ten repeated load/close cycles showed no monotonic memory growth. A separate extended reproduction reached a different RSS/PSS total, so those runs should not be treated as one continuous measurement. No forced allocator trimming or library-unloading optimization has been applied.

## Persistence, installation and diagnostics

Settings and character placement are stored in a validated, atomically replaced configuration file under XDG Config. Phrase files and installation ownership metadata are stored under XDG Data. State contains bounded diagnostic logs. The default configuration retains no notification contents or musical metadata on disk. Optional XDG Autostart launches the installed executable.

The installer stages owned binaries, desktop entry, icons and resources before replacement and checks required dynamic libraries. It preserves existing configuration and customized phrases. The release packaging script uses an explicit runtime allowlist and neutral archive metadata; high-resolution icon masters and development build products are excluded.

The diagnostic log records lifecycle and significant errors, monitor changes, flags and panic locations, with a 256 KiB rotation threshold and one backup. It does not record per-frame data, personal notification text or music metadata.

See [Modules](MODULES.md), [Animations](ANIMATIONS.md) and [Compatibility](COMPATIBILITY.md) for further details.
