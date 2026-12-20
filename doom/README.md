# OPEN DOOM 3.0.2

Fast, open-source AI desktop agent & CLI built in **pure Rust** (no Electron, no JVM overhead).

### Why pure Rust (no Java)?
Keeping the core pure Rust gives you **faster startup, far less RAM, and smaller storage** (~a few MB instead of bundling a 150–300 MB JVM runtime). Your RAM stays free for your GGUF models.

## Features
- **`engine/` GGUF Auto-Detection**: Drop as many `.gguf` files as you want into `engine/models/` (or anywhere inside `engine/` up to 2 subfolders deep). Click **Rescan GGUF models** or run `doom --models`.
- **Up to 6 Model Slots (PC-aware)**: Configure up to 6 named, role-based slots (`FAST`, `DEEP`, `CODER`, `WRITER`, `HELPER`, `CLOUD`). OPEN DOOM detects your **CPU cores and RAM** and recommends how many concurrent local GGUF slots your PC can comfortably handle (1–6).
- **Three Backends (mix & match per slot)**:
  - **Local GGUF** via bundled/auto-fetched `llama.cpp` (`llama-server`)
  - **Ollama** (auto-detects `http://127.0.0.1:11434` and pulled models)
  - **API Key** (OpenAI, OpenRouter, NVIDIA NIM, Groq, or any OpenAI-compatible URL — via Settings or env vars `OPENDOOM_API_KEY`, `OPENAI_API_KEY`, `OPENROUTER_API_KEY`, `NVIDIA_API_KEY`, `GROQ_API_KEY`)
- **Background by default, visible when you ask**: Tasks run silently in the background via shell commands & file writes. Say **"show me"** (or pass `--show` / toggle **Show on screen**) to let DOOM open pages, files, and apps visibly on screen.
- **Persistent Chats & Shared Memory**:
  - **GUI (`doom-gui`)**: Every chat auto-saves in a sidebar so you can start new chats, resume old ones, or delete them.
  - **CLI (`doom`)**: Shares the exact same `chats/` history and `memory.json` long-term memory with the GUI.
- **Pixel Mode & Modes**: Toggle between modern rounded UI with an animated orb and **Pixel mode** (Press Start 2P font + pixel mascot). Switch modes anytime (`CALM`, `SHARP`, `DOOM` or `Ctrl+1/2/3`).
- **Permission-gated Linux-friendly agent**: Asks before running shell commands, writing files, opening apps, or saving memory — allow once, this session, always this command/folder, or deny.

## Commands
### App
- `doom-gui` or `doom gui` — open the desktop application (Settings -> Models, Ollama & API, Look, Agent & Limits, Memory).

### CLI
```bash
doom "your task"              # run one task (auto-saved to chats)
doom --show "open example"    # visible on-screen mode
doom --slot 3 "fix bug"       # force slot 1..6 (default: auto-route)
doom                          # interactive mode (resumes latest chat)
doom --resume [ID]            # resume latest or specific saved chat
doom --new                    # start a fresh chat session
doom --chats                  # list saved chats
doom --models                 # PC specs + detected GGUF files + Ollama models
doom --memory                 # view shared long-term memory notes
doom --remember "fact"        # save a lasting fact to memory
doom --status                 # show paths, slots, providers, and defaults
```

Interactive CLI commands inside `doom>`:
`/new`, `/chats`, `/resume [id]`, `/memory`, `/remember <fact>`, `/forget <id>`, `/models`, `/slot <1-6|auto>`, `/show`, `/bg`, `/help`, `exit`

## One-line installs
```powershell
irm https://raw.githubusercontent.com/SupremeGoated/OpenDoom-v.1/main/doom/install.ps1 | iex
```
```sh
curl -fsSL https://raw.githubusercontent.com/SupremeGoated/OpenDoom-v.1/main/doom/install.sh | sh
```

## Notes
- Data folder: `~/.local/share/OpenDOOM` (Linux) or `%LOCALAPPDATA%\OpenDOOM` (Windows) containing `config.json`, `memory.json`, `chats/`, `permissions.txt`, and `engine/models/`.
- Files DOOM creates go to `~/DOOM` by default (configurable in Settings).
- Voice output on Linux uses `espeak-ng` (or `spd-say`).
- Pixel font: Press Start 2P (SIL Open Font License 1.1).

## Self-Coding Mode (3.0.1)
- OPEN DOOM auto-detects its own repository (`doom/Cargo.toml`) or lets you set **Source repo (self-coding)** in **Settings -> Agent & Limits** (also shown in `doom --status`).
- Agent actions now include `list`, `read`, `patch` (exact search/replace), `write` (supports 4-backtick fences so embedded ```` ``` ```` never truncates files), and `verify` (`cargo check` + `cargo test --lib`).
- Edits to existing source files are automatically backed up to `<data_dir>/backups/` before overwriting, and all actions remain permission-gated.
