#!/usr/bin/env bash
# 把 vibe-anchor 编译安装到本机：cargo build --release + 软链到 ~/.local/bin + shell hook + systemd timer。
set -euo pipefail
cd "$(dirname "$0")"
echo "==> cargo build --release"
CARGO_NET_OFFLINE="${CARGO_NET_OFFLINE:-true}" cargo build --release
echo "==> 安装别名 / shell hook / systemd ensure.timer"
./target/release/vibe-anchor install --systemd
echo "==> 体检"
./target/release/vibe-anchor doctor
