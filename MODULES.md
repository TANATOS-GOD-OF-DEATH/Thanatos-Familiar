# Modules and responsibilities

File names and responsibilities refer to the source tree prepared for the v0.1.4 release. The artwork and generalized panel-dismissal changes are included. File names may change as the project evolves.

## Main application and core

| File | Responsibility |
| --- | --- |
| main.rs | Entry point, App and Screen state, Wayland registry and output lifecycle, rendering, input dispatch, panel actions and visible/hidden event loops. |
| game.rs | Control, single-instance lock/socket and CLI commands, COSMIC fullscreen watcher, manual and automatic hidden/compact state, event polling and integration ownership. |
| config.rs | Settings, defaults, validation and legacy decoding; placement and home coordinates; atomic XDG configuration persistence, autostart and player preferences. |
| diagnostics.rs | Bounded local lifecycle journal, panic locations, independent terminal launch and signal handling. |

## Character and interface

| File | Responsibility |
| --- | --- |
| behavior.rs | Finite state machine, sleep/wake scheduling, wandering, interaction recognition, decorative actions and pose parameters. |
| sprite.rs | Pixel sprite generation and animation, alpha-aware visible regions and circular compact portrait. |
| bubble.rs | Text normalization and bitmap glyph rendering, warning/notification bubbles, unread indicator, common context-menu geometry and hover replies. |
| settings.rs | Window role and resource lifecycle, Canvas drawing, settings, music controls, timer and action hit rectangles. |
| settings/archive.rs | Inbox tabs, search, app filter, entry details, explicit read/remove/clear actions, history preferences and exclusions. |
| settings/keyboard.rs | Compositor-delivered keyboard focus, text editing with xkbcommon, Esc and focus dismissal. |
| settings/status.rs | On-demand system readings, disk names, status display and lifecycle of the GPU worker client. |

## System functionality

| File | Responsibility |
| --- | --- |
| memory.rs | /proc/meminfo parsing, independent RAM/swap alarm levels, debouncing and hysteresis. |
| history.rs | Bounded in-memory notification records, unread counts, deduplication/update handling and staged versus immediate reading. |
| notifications.rs | Passive D-Bus notification listener, bounded delivery queue, priority, lock/DND integration, desktop notification delivery and sound coordination. |
| music.rs | MPRIS player discovery and property events, player selection, playback capabilities, volume and artwork URI metadata. |
| rhythm.rs | Optional rhythm analysis, sensitivity, accent timing and lifecycle of the selected playback-stream capture. |
| capture.c | Native PipeWire bridge used by rhythm analysis. |
| sound.rs | Synthesized short event cues and event playback lifecycle. |
| gpu.rs | Internal --gpu-worker mode, bounded asynchronous NVIDIA NVML metrics and cleanup. |
| phrases.rs | Built-in and customizable phrase sets, event keys, validation, tone selection and avoidance of recent repetitions. |
| art.rs | Album-art URI policy, restricted file access, cancellation, temporary worker, bounded thumbnail cache and completion signaling. |
| art.c | Optional dynamically loaded libcurl, libpng, libturbojpeg and libwebp bridge, bounded downloading and decoding. |

## Resources and packaging

| File or directory | Responsibility |
| --- | --- |
| build.rs | Builds the native C bridges; standard Cargo build produces the Rust executable. |
| assets/glyphs.bin and assets/extra.bin | Embedded bitmap glyph masks, including extended characters. |
| assets/hicolor | Approved launcher PNGs, 16, 24, 32, 48, 64, 128 and 256 px. |
| assets/menu-icon.rgba | Embedded exact RGBA pixels of the provided 32 px launcher icon used in menu headers. |
| characters/oleg | Four standard editable phrase files; installed user copies are kept separate from sources. |
| protocols/cosmic-toplevel.xml | COSMIC toplevel protocol subset used for event-driven fullscreen matching. |
| install.sh, uninstall.sh, package.sh | User installation, ownership manifest, updates, removal and XDG layout. |
| release.sh | Local release archive allowlist, neutral metadata and SHA-256 generation. |

## Main interactions

1. Wayland input enters main.rs. Menu rows identify actions through bubble.rs; panel buttons use settings.rs hit rectangles. State changes reach Control or Behavior, and rendering is refreshed when needed.
2. Behavior computes a Pose, and sprite.rs generates the pixels. Main submits a new buffer only as needed and derives the input region.
3. Control polls the D-Bus, IPC, PipeWire and other event descriptors. Memory deadlines feed memory.rs; its alerts reach the bubble, history and sound systems.
4. notifications.rs receives system notification events and updates history.rs. The inbox view uses history records and explicit/staged read actions; the unread indicator tracks the resulting count.
5. The music panel reads the selected player from music.rs, dispatches controls through MPRIS and feeds the playing state into Behavior. rhythm.rs modifies accents only when its configured capture is active.
6. In the v0.1.4, the visible music panel supplies the selected artwork key to art.rs. On completion, its poll descriptor wakes the loop. The current thumbnail is drawn inside the existing record-sleeve rectangle.
7. The system panel's status deadline triggers local readings and, where required, requests the GPU child. Closing the panel drops worker resources.
8. Config changes validate and persist settings, then update the relevant components. Mode changes suspend resources according to normal, compact and fully hidden state.

The current implementation uses shared state through the existing application/controller interfaces, rather than a separate daemon or event broker.
