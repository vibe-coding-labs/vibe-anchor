#!/usr/bin/env bash
# 发版版本一致性守卫（T5 验收 #1）：
#   tag（形如 vX.Y.Z）去掉 v 前缀后必须等于 Cargo.toml 的 package.version。
# release.yml 在打包前用 GITHUB_REF_NAME 调本脚本，不一致直接失败。
#
# 用法：
#   bash tests/release_version_guard.sh            # 读 GITHUB_REF_NAME；本地无则取 exact tag 或按 Cargo.toml 版本自检
#   bash tests/release_version_guard.sh v0.2.0     # 显式指定 tag
#   bash tests/release_version_guard.sh --cargo <Cargo.toml 替代路径> <tag>  # 单测模拟不一致
# 退出码：一致 0；不一致 / tag 格式不对 / 读不到版本 非 0。
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CARGO_TOML="$ROOT/Cargo.toml"
if [ "${1:-}" = "--cargo" ]; then
  CARGO_TOML="$2"
  shift 2
fi
# 只取 [package] 段的 version（避免误读依赖段的 version）。
CARGO_VERSION="$(awk '
  /^\[package\]/ { in_pkg = 1; next }
  /^\[/ { in_pkg = 0 }
  in_pkg && /^[[:space:]]*version[[:space:]]*=/ {
    sub(/^[[:space:]]*version[[:space:]]*=[[:space:]]*/, "")
    gsub(/"/, "")
    gsub(/[[:space:]]*$/, "")
    print
    exit
  }
' "$CARGO_TOML")"
if [ -z "$CARGO_VERSION" ]; then
  echo "release_version_guard: 无法从 $CARGO_TOML 读取 [package] version" >&2
  exit 1
fi
TAG="${1:-${GITHUB_REF_NAME:-}}"
if [ -z "$TAG" ]; then
  # 本地无 GITHUB_REF_NAME 时：优先取指向当前提交的 exact tag，没有就按当前
  # Cargo.toml 版本自检（等价于“源码自身版本自洽”），保证无参数本地调用可用。
  TAG="$(git -C "$ROOT" describe --tags --exact-match 2>/dev/null || true)"
fi
if [ -z "$TAG" ]; then
  TAG="v${CARGO_VERSION}"
  echo "release_version_guard: 未提供 tag，按 Cargo.toml 版本自检 tag=$TAG"
fi
case "$TAG" in
  v*) ;;
  *)
    echo "release_version_guard: tag 必须以 v 开头，实际是 '$TAG'" >&2
    exit 2
    ;;
esac
TAG_VERSION="${TAG#v}"
if [ "$TAG_VERSION" != "$CARGO_VERSION" ]; then
  echo "release_version_guard: tag '$TAG'（版本 $TAG_VERSION）与 Cargo.toml package.version '$CARGO_VERSION' 不一致；" >&2
  echo "  发版前请先把 Cargo.toml 的 version 改成 $TAG_VERSION 再打 tag。" >&2
  exit 1
fi
echo "release_version_guard: OK tag=$TAG Cargo.toml version=$CARGO_VERSION"
