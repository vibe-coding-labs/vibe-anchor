#!/usr/bin/env bash
# vibe-anchor 安装脚本。
#
# 两种模式：
#   - source ：在源码树里 cargo build --release 后安装到本机（原行为）
#   - release：从 GitHub Release 下载预编译二进制 + SHA256SUMS 校验后安装
#
# 自动选择（默认 auto）：脚本位于含 Cargo.toml 的源码树中则走 source，否则走 release
# （例如 `curl -fsSL https://github.com/vibe-coding-labs/vibe-anchor/releases/latest/download/install.sh | bash`）。
#
# 环境变量：
#   VIBE_ANCHOR_MODE=auto|source|release   安装模式（默认 auto）
#   VIBE_ANCHOR_VERSION=latest|v0.1.0       要安装的版本（release 模式；默认 latest）
#   VIBE_ANCHOR_INSTALL_DIR=~/.local/bin    二进制安装目录（release 模式）
#   VIBE_ANCHOR_REPO=vibe-coding-labs/vibe-anchor
#   VIBE_ANCHOR_NO_INSTALL=1                只装二进制，不运行 `vibe-anchor install`
#   VIBE_ANCHOR_NO_DOCTOR=1                 跳过最后的 `vibe-anchor doctor`
#   CARGO_NET_OFFLINE=true                  source 模式下的 cargo 离线开关
set -euo pipefail

REPO="${VIBE_ANCHOR_REPO:-vibe-coding-labs/vibe-anchor}"
MODE="${VIBE_ANCHOR_MODE:-auto}"
VERSION="${VIBE_ANCHOR_VERSION:-latest}"
INSTALL_DIR="${VIBE_ANCHOR_INSTALL_DIR:-$HOME/.local/bin}"

die() {
  echo "install.sh: $*" >&2
  exit 1
}

usage() {
  sed -n '2,20p' "$0" 2>/dev/null || true
}

# 解析脚本自身所在目录（管道执行时 BASH_SOURCE 可能为空）
SCRIPT_DIR=""
if [ -n "${BASH_SOURCE[0]:-}" ] && [ -f "${BASH_SOURCE[0]}" ]; then
  SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
fi

detect_mode() {
  if [ "$MODE" != "auto" ]; then
    case "$MODE" in
      source|release) echo "$MODE" ;;
      *) die "未知 VIBE_ANCHOR_MODE=$MODE（支持 auto|source|release）" ;;
    esac
    return
  fi
  if [ -n "$SCRIPT_DIR" ] && [ -f "$SCRIPT_DIR/Cargo.toml" ] && [ -f "$SCRIPT_DIR/src/main.rs" ]; then
    echo "source"
  else
    echo "release"
  fi
}

# 把 uname 映射成 release 构建目标三元组
detect_target() {
  local os arch
  os="$(uname -s)"
  arch="$(uname -m)"
  case "$os:$arch" in
    Linux:x86_64|Linux:amd64) echo "x86_64-unknown-linux-gnu" ;;
    Linux:aarch64|Linux:arm64) echo "aarch64-unknown-linux-gnu" ;;
    Darwin:x86_64|Darwin:amd64) echo "x86_64-apple-darwin" ;;
    Darwin:arm64|Darwin:aarch64) echo "aarch64-apple-darwin" ;;
    *) die "不支持的平台：$os/$arch（可设 VIBE_ANCHOR_MODE=source 从源码构建）" ;;
  esac
}

sha256_of() {
  local file="$1"
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$file" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$file" | awk '{print $1}'
  else
    die "找不到 sha256sum 或 shasum，无法校验 SHA256"
  fi
}

verify_sha256() {
  local file="$1" sums="$2" name expected actual
  name="$(basename "$file")"
  expected="$(awk -v n="$name" '{f=$2; sub(/^\*/, "", f); if (f == n) {print $1; exit}}' "$sums")"
  [ -n "$expected" ] || die "SHA256SUMS 中没有 $name 的条目"
  actual="$(sha256_of "$file")"
  if [ "$expected" != "$actual" ]; then
    die "SHA256 校验失败：$name expected=$expected actual=$actual"
  fi
  echo "==> SHA256 校验通过：$name ($actual)"
}

install_release() {
  local target asset_tag target_triple tmp asset sums bin
  target_triple="$(detect_target)"
  if ! command -v curl >/dev/null 2>&1; then
    die "release 模式需要 curl（或设 VIBE_ANCHOR_MODE=source 从源码构建）"
  fi
  if [ "$VERSION" = "latest" ]; then
    local url
    url="$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/$REPO/releases/latest")" ||
      die "无法解析最新 release 版本"
    asset_tag="${url##*/}"
    case "$asset_tag" in v[0-9]*) ;; *) die "无法解析最新 release tag（$url）" ;; esac
  else
    case "$VERSION" in
      v*) asset_tag="$VERSION" ;;
      *) asset_tag="v$VERSION" ;;
    esac
  fi
  local version_no_v="${asset_tag#v}"
  asset="vibe-anchor-${version_no_v}-${target_triple}.tar.gz"
  local base_url="https://github.com/$REPO/releases/download/${asset_tag}"
  tmp="$(mktemp -d)"
  # shellcheck disable=SC2064
  trap "rm -rf '$tmp'" EXIT

  echo "==> 下载 $asset ($asset_tag)"
  curl -fsSL --retry 3 -o "$tmp/$asset" "$base_url/$asset" || die "下载失败：$base_url/$asset"
  curl -fsSL --retry 3 -o "$tmp/SHA256SUMS" "$base_url/SHA256SUMS" || die "下载失败：$base_url/SHA256SUMS"
  verify_sha256 "$tmp/$asset" "$tmp/SHA256SUMS"

  tar -C "$tmp" -xzf "$tmp/$asset"
  bin="$tmp/vibe-anchor-${version_no_v}-${target_triple}/vibe-anchor"
  [ -f "$bin" ] || die "压缩包里缺少可执行文件：$bin"

  mkdir -p "$INSTALL_DIR"
  install -m 0755 "$bin" "$INSTALL_DIR/vibe-anchor"
  echo "==> 已安装 $INSTALL_DIR/vibe-anchor ($("$INSTALL_DIR/vibe-anchor" --version 2>/dev/null || echo unknown))"
  INSTALLED_BIN="$INSTALL_DIR/vibe-anchor"
}

install_source() {
  [ -n "$SCRIPT_DIR" ] && [ -f "$SCRIPT_DIR/Cargo.toml" ] ||
    die "source 模式需要在源码树内运行（找不到 Cargo.toml；脚本路径：${SCRIPT_DIR:-<piped>}）"
  cd "$SCRIPT_DIR"
  echo "==> cargo build --release"
  CARGO_NET_OFFLINE="${CARGO_NET_OFFLINE:-true}" cargo build --release
  INSTALLED_BIN="$SCRIPT_DIR/target/release/vibe-anchor"
}

main() {
  case "${1:-}" in
    -h|--help) usage; exit 0 ;;
    "") ;;
    *) die "未知参数：$1（支持 --help）" ;;
  esac
  local mode
  mode="$(detect_mode)"
  echo "==> 安装模式：$mode"
  if [ "$mode" = "source" ]; then
    install_source
  else
    install_release
  fi
  if [ "${VIBE_ANCHOR_NO_INSTALL:-0}" != "1" ]; then
    echo "==> 安装别名 / shell hook / systemd ensure.timer"
    "$INSTALLED_BIN" install --systemd
  fi
  if [ "${VIBE_ANCHOR_NO_DOCTOR:-0}" != "1" ]; then
    echo "==> 体检"
    "$INSTALLED_BIN" doctor
  fi
}

main "$@"
