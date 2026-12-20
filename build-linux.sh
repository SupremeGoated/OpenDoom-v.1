#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$ROOT/doom"

if ! command -v cargo >/dev/null 2>&1; then
  echo "Rust/Cargo is missing. Install rustup from https://rustup.rs/ and reopen the terminal." >&2
  exit 1
fi
if ! command -v pkg-config >/dev/null 2>&1; then
  echo "pkg-config is missing. Debian/Ubuntu: sudo apt install pkg-config libxkbcommon-dev libgl1-mesa-dev libx11-dev libxcursor-dev libxrandr-dev libxi-dev" >&2
  exit 1
fi

printf '\n== Rust toolchain ==\n'
rustc --version
cargo --version
printf '\n== Tests ==\n'
cargo test --locked
printf '\n== Release build ==\n'
cargo build --release --locked
printf '\nBuilt binaries:\n  %s\n  %s\n' "$ROOT/doom/target/release/doom" "$ROOT/doom/target/release/doom-gui"

printf '\nTip: if a Wayland desktop shows graphics glitches, run with WINIT_UNIX_BACKEND=x11 ./doom/target/release/doom-gui\n'
