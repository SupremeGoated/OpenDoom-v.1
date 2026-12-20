#!/bin/sh
# OPEN DOOM (Linux/Debian/Ubuntu):  curl -fsSL https://raw.githubusercontent.com/SupremeGoated/OpenDoom-v.1/main/doom/install.sh | sh
set -e
# Requires repo pushed to GitHub and doom-build.yml publishing the "doom-latest" release.
tmp=$(mktemp -d)
curl -fL "https://github.com/SupremeGoated/OpenDoom-v.1/releases/download/doom-latest/open-doom_amd64.deb" -o "$tmp/open-doom.deb"
sudo apt install -y "$tmp/open-doom.deb"
echo "Installed. Terminal: doom (CLI), doom gui (app). Also in your app menu as OPEN DOOM. Voice out: sudo apt install espeak-ng"
