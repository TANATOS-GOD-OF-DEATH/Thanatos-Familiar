# Changelog

Version history for Thanatos Familiar. Early development entries summarize milestones retained in the project; they do not imply that every early milestone has a separately published Git tag.

## v0.1.4 — Album artwork and panel dismissal

This release contains the following changes.

- Unified panel dismissal based on observed local outside clicks, compositor keyboard focus and Esc. External clicks that leave focus unchanged remain unobservable under Wayland.
- Album artwork from MPRIS artUrl inside the existing music panel. File and HTTP(S) sources, PNG/JPEG/WebP, bounded asynchronous loading, cancellation, thumbnail cache and placeholder.
- Memory investigation found that retained RSS after network artwork is mainly associated with newly mapped libraries and free-but-still-resident glibc allocator pages. About 4.59 MiB in a worker-thread arena was reported free to the allocator while remaining resident. Ten repeated load/close cycles showed no monotonic accumulation. No forced allocator trimming or library unloading has been applied.

## v0.1.3 — Cosmetic renovation / Косметический ремонт

Installed local milestone.

- Corrected manual read actions in the inbox and retained deferred archive of viewed entries.
- Synchronized automatic fullscreen behavior with the character's output; retained optional all-output scope.
- Expanded independent compact portrait sizes to 24–128 logical px and enabled wheel scaling.
- Redesigned main and compact menus around common rendering/hit geometry. Grouped settings into nine categories, including sound and application settings.
- Added reset confirmation and adapted panel/menu extents to small screens.
- Approved launcher icon pack in seven PNG sizes, installer ownership migration and sanitized release packaging.
- Subsequent approved menu refinement increased spacing, removed the quick automatic-hide row while retaining the settings option, and moved context replies into a separate hover-driven area.

## v0.1.2 — Correspondence Management / Разбор корреспонденции

Tagged baseline. The associated GitHub release was prepared as a draft; the tag is the version-control reference for this milestone.

- Separate New and Archive tabs; staged reading of viewed notifications, search, app filter, removal and archive clearing.
- Escape and keyboard-focus dismissal of the inbox.
- Per-monitor fullscreen behavior by default, optional all-monitor scope.
- Temperature units use °C; local packaging and bilingual public-facing documentation.
- MIT license for project-owned components, preserved third-party notices and neutral release archive metadata.

## v0.1.1 — Rent, not a mortgage / Аренда вместо ипотеки

- Moved NVIDIA NVML into an internal temporary worker process used only while the system status panel is open.
- Added bounded non-blocking responses, cleanup and driver-error handling.

## v0.1.0 — Probation passed / Испытательный срок пройден

- Stability review, hardened installation and bounded-input/resource handling.
- Corrections to notification handling and operational reliability.

## Early development milestones

| Version | Implemented milestone |
| --- | --- |
| v0.0.24 — School of Dance | Continuous dance phase, smoothed rhythm accents, sleeping pet reaction, shake detection and improved sleep/wake transitions. |
| v0.0.23 — Literacy courses | Expanded Unicode glyphs and visual fallback, custom disk labels, memory settings and customizable external phrase sets with repetition suppression. |
| v0.0.22 — Official employment | User-level installer/uninstaller, XDG desktop launcher and independent terminal launch, single-instance behavior and autostart integration. |
| v0.0.21 — Compact employee | Static compact portrait, unread indicator, drag/expand and compact/full-hide fullscreen choices. Existing monitoring and timer continued in compact mode. |
| v0.0.20 — Work discipline | Bounded diagnostic log, cyclic sleep, walking movement modes and recall command. |
| v0.0.19 — Comfortable working conditions | Optional player-specific MPRIS volume control, snapping to screen edges and occasional character remarks. |
| v0.0.18 — Voice from the Abyss | Short synthesized notification, critical memory and timer sound cues with category and volume controls. |
| v0.0.17 — System status report | On-demand PC status panel and optional XDG autostart. |
| v0.0.16 — Unauthorized leave | Autonomous levitation walks, home point, radius and return behavior. |
| v0.0.15 — The intern has feelings | Petting, drag-release and hood/cloak/yawn decorative reactions. |
| v0.0.14 — Stop poking me | Mouse-wheel size changes and repeated-click irritation. |
| v0.0.13 — Intern, set a timer | Single monotonic countdown timer, presets and custom duration. |
| v0.0.12 — Afterlife office | Bounded notification history, unread indicator, filters and record handling. |
| v0.0.11 — Levitation above all | Legless levitating character poses across ordinary, sleep and dance states. |
| v0.0.10 — Fixing mistakes | Pose proportion corrections; optional rather than compulsory automatic fullscreen hiding. |
| v0.0.9 — Sense of rhythm | Optional PipeWire playback analysis and rhythm accents. |
| v0.0.8 — DJ from the Abyss | MPRIS playback controls, player selection, music-related dance and remarks. |
| v0.0.7 — Employee ID | Native settings window, XDG persistence, appearance, personality and integration controls. |
| v0.0.6 — Messenger of death | Passive D-Bus system notifications, bounded queue, priorities and privacy-aware delivery. |
| v0.0.5 — Smoke break | Fully hidden mode, manual controls and event-driven automatic fullscreen behavior. |
| v0.0.4 — First duties | RAM and swap monitoring, threshold alerts and text bubbles. |
| v0.0.3 — Probation | Idle, Sitting, Sleeping and Dragging behavior, sleep and wake transitions. |
| v0.0.2 | Incremental refinement of the original pixel-art character. |
| v0.0.1 — Awakening | Initial native transparent desktop character, idle animation, dragging and context-menu exit. |

## Historical measured results

At 128 px and 12 FPS on the tested hardware, the historical v0.1.1 comparison used 5.51 MiB RSS, 2.21 MiB PSS and 0.02020% CPU; v0.1.2 used 5.61 MiB RSS, 2.17 MiB PSS and 0.01761% CPU. CPU was divided by the 12 logical CPUs; the test was 15 seconds after a 3-second warm-up with notifications enabled and no wandering/chatter. See the project history for other measurements.

The v0.1.4 investigation used separate isolated release runs: 5.65 MiB RSS and 2.20 MiB PSS before artwork; 13.51 MiB RSS and 5.51 MiB PSS after the first HTTP image and panel closure; 17.76 MiB RSS and 9.69 MiB PSS in a separate extended reproduction. These are different test sequences and should not be read as one continuous run. They also differ from the historical COSMIC benchmark. In a separate ten-cycle test, no monotonic memory accumulation was observed.
