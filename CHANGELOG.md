# Changelog

## 0.1.2 — Correspondence sorting

- Separate New and Archive tabs, deferred read marking of visible entries, Escape and keyboard-focus dismissal.
- Per-monitor fullscreen behavior by default with optional global scope.
- CPU and GPU temperature units use °C.
- Local release packaging, public-facing bilingual documentation, attribution notices.
- MIT license for project-owned components, Rust standard-library notices and sanitized release archive metadata.

## 0.1.1 — Rent, not a mortgage

- NVIDIA metrics in a temporary child process; memory and descriptors released after closing the status panel.

## 0.1.0 — Probation passed

- Stability audit, installation hardening, bounded input, resource and notification fixes.

## 0.0.x

- Initial desktop companion, animation and behavior, memory monitoring, notifications, settings, music, timer, compact mode, sound and user installation.

### 0.1.2 measured comparison

Isolated release builds at 128 px/12 FPS on COSMIC, 15 s after a 3 s warm-up, notifications enabled, no walking or chatter. RSS/PSS from smaps_rollup, CPU from schedstat divided by 12 logical CPUs. v0.1.1 RSS 5.51 MiB, PSS 2.21 MiB, CPU 0.02020%; v0.1.2 RSS 5.61 MiB, PSS 2.17 MiB, CPU 0.01761%. Both had 10 descriptors; the observed sprite frame counts were 166 and 138 respectively. Small differences are within the variability of these short tests.
