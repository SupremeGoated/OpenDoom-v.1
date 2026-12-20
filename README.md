# OPEN DOOM 3.0.2

Fast, open-source AI desktop agent & CLI built in **pure Rust** — no Electron, no JVM overhead, low RAM & storage.

> **Why pure Rust (no Java)?** Adding a JVM would add ~150–300 MB of storage and extra RAM/startup overhead, leaving less memory for your local GGUF models. Pure Rust gives faster startup, a tiny binary, and direct OS performance.

## 3.0.0 — Stability and recovery-focused release

This release preserves the v0.3 feature set and hardens persistence: config, chat sessions, and shared memory are written through sibling temporary files, flushed, then atomically renamed. On Unix, persisted state files are created with owner-only permissions; Windows replacement uses a rollback backup. This reduces the chance that an interrupted write leaves a truncated JSON file.

## Highlights
- **`engine/models/` GGUF Auto-Detection** — Drop as many `.gguf` models as you want into `engine/models/` (or anywhere inside `engine/` up to 2 subfolders deep). OPEN DOOM automatically scans and detects them in both GUI and CLI.
- **Up to 6 PC-Aware Model Slots** — Configure up to 6 named, role-based slots (`FAST`, `DEEP`, `CODER`, `WRITER`, `HELPER`, `CLOUD`). Auto-detects CPU cores & RAM and recommends how many local GGUF slots your PC can handle (1–6).
- **Local GGUF + Ollama + API Keys** — Mix and match per slot:
  - **Local GGUF** via `llama.cpp` (`llama-server`)
  - **Ollama** (auto-detects `http://127.0.0.1:11434` and pulled models)
  - **API Key** (OpenAI, OpenRouter, NVIDIA NIM, Groq, or any OpenAI-compatible URL via Settings or env vars `OPENDOOM_API_KEY`, `OPENAI_API_KEY`, `OPENROUTER_API_KEY`, `NVIDIA_API_KEY`, `GROQ_API_KEY`)
- **Background by Default, Visible on Request** — Actions run silently in the background via shell commands & file writes. Say **"show me"** (or pass `--show` / toggle **Show on screen**) to watch actions visibly on screen.
- **Crash-resistant Persistent Chats & Shared Memory** — GUI auto-saves every chat in a sidebar (new, resume, delete). CLI shares the exact same `chats/` history and `memory.json` long-term memory with the GUI. Writes use atomic replacement to avoid half-written state files.
- **Pixel Mode & Modes** — Toggle between modern rounded UI (animated orb) and **Pixel mode** (Press Start 2P font + pixel mascot). Switch modes anytime (`CALM`, `SHARP`, `DOOM`, or `Ctrl+1/2/3`).
- **Linux-Friendly & Permission-Gated** — Every shell command, file write, app open, or memory save asks permission first (this time / this session / always this command or folder / deny).

## Upgrade and data safety

- Existing user data remains in `~/.local/share/OpenDOOM`; this release does not migrate, delete, or reset it.
- GGUF files belong in `engine/models/` or the configured data directory. Model files are intentionally excluded from source archives and Git.
- Before upgrading an existing installation, close OPEN DOOM and make a separate copy of `~/.local/share/OpenDOOM`.
- Never run `make clean` as part of an upgrade if you keep models under the project build tree.

## Quick Start (Build from Source on Linux)
```bash
# Ubuntu / Debian build deps
sudo apt-get update && sudo apt-get install -y \
  libxkbcommon-dev libgl1-mesa-dev libx11-dev libxcursor-dev \
  libxrandr-dev libxi-dev libwayland-dev espeak-ng

# Build, test & run (build-linux.sh does not install packages or delete files)
./build-linux.sh
./doom/target/release/doom-gui    # desktop app
./doom/target/release/doom        # CLI (interactive, resumes latest chat)
```

## One-Line Installs (from GitHub Releases `doom-latest`)
**Windows (PowerShell):**
```powershell
irm https://raw.githubusercontent.com/SupremeGoated/OpenDoom-v.1/main/doom/install.ps1 | iex
```
**Linux (Debian / Ubuntu):**
```sh
curl -fsSL https://raw.githubusercontent.com/SupremeGoated/OpenDoom-v.1/main/doom/install.sh | sh
```

## CLI Commands
```bash
doom "your task"              # run one task (auto-saved to chats)
doom --show "open example"    # visible on-screen mode
doom --slot 3 "fix bug"       # pin slot 1..6 (default: auto-route)
doom                          # interactive mode (resumes latest chat)
doom --resume [ID]            # resume latest or specific saved chat
doom --new                    # start a fresh chat session
doom --chats                  # list saved chats
doom --models                 # PC specs + detected GGUF files + Ollama models
doom --memory                 # view shared long-term memory notes
doom --remember "fact"        # save a lasting fact to memory
doom --status                 # show paths, slots, providers, and defaults
doom gui                      # launch the desktop application
```
Interactive commands inside `doom>`:
`/new`, `/chats`, `/resume [id]`, `/memory`, `/remember <fact>`, `/forget <id>`, `/models`, `/slot <1-6|auto>`, `/show`, `/bg`, `/help`, `exit`

## Repository Layout
```text
.
├── .github/workflows/doom-build.yml   # Windows (.exe, .zip, .msi) + Linux (.deb, AppImage) CI
├── doom/                              # Pure-Rust GUI + CLI crate (v3.0.2)
│   ├── src/
│   │   ├── hardware.rs                # CPU/RAM detection & 1..6 slot recommendation
│   │   ├── config.rs                  # 6-slot config, provider settings, GGUF scanner
│   │   ├── storage.rs                 # Persistent chats & shared memory
│   │   ├── engine.rs                  # Local llama.cpp, Ollama, API streaming & router
│   │   ├── agent.rs                   # Mode prompts, action parsing, permissions, TTS
│   │   ├── main.rs                    # eframe/egui GUI (Pixel + Modern modes)
│   │   └── bin/doom-cli.rs            # Linux-friendly CLI
│   ├── assets/                        # Icon + Press Start 2P font (OFL)
│   ├── packaging/                     # Linux AppRun & .desktop entry
│   ├── wix/                           # Windows MSI installer definition
│   ├── install.ps1                    # Windows one-line installer
│   └── install.sh                     # Linux one-line installer
├── engine/models/                     # Drop local .gguf files here (gitignored)
├── Makefile                           # Quick build/test/run targets
├── LICENSE                            # Apache License 2.0
└── NOTICE                             # Attributions
```

## Notes
- Data folder: `~/.local/share/OpenDOOM` (Linux) or `%LOCALAPPDATA%\OpenDOOM` (Windows) — stores `config.json`, `memory.json`, `chats/`, `permissions.txt`, and downloaded `engine/models/`.
- Files created by the agent go to `~/DOOM` by default (configurable in Settings).
- Voice output on Linux uses `espeak-ng` (or `spd-say`).
- Licensed under [Apache 2.0](LICENSE). See [NOTICE](NOTICE) for credits.

## Self-Coding Mode (3.0.1)
- OPEN DOOM auto-detects its own repository (`doom/Cargo.toml`) or lets you set **Source repo (self-coding)** in **Settings -> Agent & Limits** (also shown in `doom --status`).
- Agent actions now include `list`, `read`, `patch` (exact search/replace), `write` (supports 4-backtick fences so embedded ```` ``` ```` never truncates files), and `verify` (`cargo check` + `cargo test --lib`).
- Edits to existing source files are automatically backed up to `<data_dir>/backups/` before overwriting, and all actions remain permission-gated.
