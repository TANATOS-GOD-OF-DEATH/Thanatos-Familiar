# Contributing

The project is licensed under MIT (see [LICENSE](LICENSE)). Keep contributions local until the owner approves first publication.

Use Rust and the existing native Wayland rendering/event loop. Avoid adding polling, heavy dependencies or new services without an explicit need. Preserve user configuration and phrase compatibility.

Run `cargo fmt --check` (or format touched files), `cargo test --locked --offline`, `cargo build --release --locked --offline`, and relevant regressions under `tests/`. Use isolated XDG directories and synthetic notifications for manual tests. Do not include personal notification text, user settings, diagnostic logs, tokens, personalized phrases, build caches or developer machine paths in changes.

Describe actual desktop and hardware tests separately from simulated events. Third-party resources require provenance and license notices.
