# Changelog

## 3.0.2
- Replaced all legacy persona names and prompts in `doom/src/config.rs`, `doom/src/agent.rs`, `NOTICE`, and docs with original OPEN DOOM modes (`CALM`, `SHARP`, `DOOM`, defaulting to `DOOM`).
- Removed the legacy pixel mascot name from UI labels and docs.
- Fixed the 3-vs-4 tuple destructuring compile error in `doom/src/agent.rs` (`parse_fenced_blocks`).
- Bumped version strings to `3.0.2` across `VERSION`, `doom/Cargo.toml`, `doom/Cargo.lock`, `doom/wix/main.wxs`, `doom/src/engine.rs`, and docs.

## 3.0.1
- Replaced the old placeholder icon with a redesigned 256x256 cyber-doom helmet emblem (`doom/assets/open-doom.png`) and wired a 64x64 RGBA window icon (`doom/assets/open-doom-64.rgba`) directly into `doom-gui`.
- Upgraded the Pixel-mode mascot in `doom/src/main.rs` to a matching cyber-visor mech helmet.
- Added safe self-coding support in `doom/src/agent.rs`: variable-length fence parsing (4-backtick blocks so files containing ```` ``` ```` never truncate), `list`, `read`, `patch` (exact unique search/replace), `verify` (`cargo check` + `cargo test --lib`), `@repo/...` path resolution with auto-detection, automatic backups under `<data_dir>/backups/`, and larger 12,000–14,000 char compiler/file outputs while keeping permission gates intact.
- Fixed Linux Wayland support in `doom/Cargo.toml` by enabling `eframe`'s `wayland` feature alongside `x11`.
- Fixed silent `llama-server` crashes in `doom/src/engine.rs`: bound `--host 127.0.0.1`, captured stderr to `engine-<port>.log`, checked `try_wait()` during health polling for instant failure diagnostics, waited on killed processes to prevent port races, and replaced `--strip-components=1` tar extraction with recursive flattening.
- Fixed `find_model()` search depth to match `scan_gguf_dir()` (2 subfolders deep), fixed the GUI Stop button state reset, and removed the hardcoded `slot == 1` unlimited override.

## 3.0.0
- Bumped application version to 3.0.0.
- Added crash-resistant atomic persistence for config, chats, and memory.
- On Unix, state files written by the persistence layer use owner-only permissions (0600).
- Preserved existing configuration schema and legacy v0.2 migration behavior.
- Preserved GGUF/model directories as user-managed data; no models are bundled or removed.

## 0.3.0
- Six configurable model slots, local GGUF/Ollama/OpenAI-compatible providers, persistent chats and memory, GUI and CLI.
