#!/usr/bin/env bash
# 自动更新端到端：用 127.0.0.1 上的本地静态服务模拟 GitHub Releases，
# 走真实 HTTP（curl）验证 vibe-anchor update 的四条路径：
#   1. --check：已是最新 → 0；有新版本 → 2（另有旧版本比较）
#   2. 真实下载 + 替换：装到一个临时「安装目录」，断言 --version 变成新版
#   3. SHA256 不符：中止、旧二进制原封不动
#   4. 网络不可用 / 资产不存在：清晰报错，不静默成功
#
# 服务端目录结构模仿 release：
#   <base>/<tag>/vibe-anchor-<ver>-<triple>.tar.gz
#   <base>/<tag>/SHA256SUMS
#   <api>            releases/latest 的 JSON
#
# 用法：bash tests/update_e2e.sh [vibe-anchor 二进制路径]
# 依赖：python3（起本地服务）、curl、tar、sha256sum/shasum。
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${1:-${VA_BIN:-}}"
if [ -z "$BIN" ]; then
  for cand in "$ROOT/target/release/vibe-anchor" "$ROOT/target/debug/vibe-anchor"; do
    [ -x "$cand" ] || continue
    if [ -z "$BIN" ] || [ "$cand" -nt "$BIN" ]; then BIN="$cand"; fi
  done
fi
if [ -z "$BIN" ] || [ ! -x "$BIN" ]; then
  echo "SKIP: 找不到 vibe-anchor 二进制（先 cargo build --release）"
  exit 0
fi
# 转成绝对路径：后面会 cd / chdir 到临时目录
BIN="$(cd "$(dirname "$BIN")" && pwd)/$(basename "$BIN")"

pass=0 fail=0
ok() { pass=$((pass + 1)); echo "  ✓ $1"; }
bad() { fail=$((fail + 1)); echo "  ✗ $1"; }

TMP="$(mktemp -d "${TMPDIR:-/tmp}/va-upd-e2e.XXXXXX")"
SERVER_PID=""
cleanup() {
  if [ -n "$SERVER_PID" ]; then
    kill "$SERVER_PID" 2>/dev/null
    wait "$SERVER_PID" 2>/dev/null
  fi
  rm -rf "$TMP"
}
trap cleanup EXIT

command -v python3 >/dev/null 2>&1 || { echo "SKIP: 需要 python3 起本地服务"; exit 0; }
command -v curl >/dev/null 2>&1 || { echo "SKIP: 需要 curl"; exit 0; }

platform_triple() {
  local os arch
  os="$(uname -s)"
  arch="$(uname -m)"
  case "$os:$arch" in
    Linux:x86_64|Linux:amd64) echo "x86_64-unknown-linux-gnu" ;;
    Linux:aarch64|Linux:arm64) echo "aarch64-unknown-linux-gnu" ;;
    Darwin:x86_64|Darwin:amd64) echo "x86_64-apple-darwin" ;;
    Darwin:arm64|Darwin:aarch64) echo "aarch64-apple-darwin" ;;
    *) echo "" ;;
  esac
}
TRIPLE="$(platform_triple)"
[ -n "$TRIPLE" ] || { echo "SKIP: 不支持的本机平台"; exit 0; }

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  else
    shasum -a 256 "$1" | awk '{print $1}'
  fi
}

# 构造一个假的 release：subdir/<tag>/...，其中二进制是一个「断言用」的假程序
make_release() {
  local subdir="$1" version="$2" body="$3"
  local tag="v$version" asset="vibe-anchor-$version-$TRIPLE.tar.gz"
  local d="$subdir/$tag"
  mkdir -p "$d/pack/vibe-anchor-$version-$TRIPLE"
  # 假可执行文件：支持 --version（输出含 vibe-anchor）与 install（原样记录调用）。
  # 不能是真实二进制：e2e 要验证「替换后跑的确实是下载来的那个程序」，
  # 用 ONE 标记区分版本。
  cat > "$d/pack/vibe-anchor-$version-$TRIPLE/vibe-anchor" <<EOF
#!/bin/sh
case "\${1:-}" in
  --version) echo "vibe-anchor $version ($body)" ;;
  install) echo "INSTALLED-BY-FAKE \$(dirname "\$0")" ;;
  *) echo "fake \$version \$*" ;;
esac
exit 0
EOF
  chmod 755 "$d/pack/vibe-anchor-$version-$TRIPLE/vibe-anchor"
  tar -C "$d/pack" -czf "$d/$asset" "vibe-anchor-$version-$TRIPLE"
  rm -rf "$d/pack"
  if [ "${4:-good}" = "good" ]; then
    ( cd "$d" && sha256_of "$asset" | awk -v n="$asset" '{print $1"  "n}' > SHA256SUMS )
  else
    ( cd "$d" && printf '%064d  %s\n' 0 "$asset" > SHA256SUMS )
  fi
}

API_PORT_FILE="$TMP/port"
mkdir -p "$TMP/srv/v0.0.1" "$TMP/srv/v9.9.9"
make_release "$TMP/srv" "0.0.1" "old"
make_release "$TMP/srv" "9.9.9" "new"
# 坏校验和的版本 v8.8.8
make_release "$TMP/srv" "8.8.8" "bad" "bad"

cat > "$TMP/latest.json" <<EOF
{"tag_name":"v9.9.9","assets":[{"name":"vibe-anchor-9.9.9-$TRIPLE.tar.gz"},{"name":"SHA256SUMS"}]}
EOF
cat > "$TMP/latest-old.json" <<EOF
{"tag_name":"v0.0.1","assets":[{"name":"vibe-anchor-0.0.1-$TRIPLE.tar.gz"},{"name":"SHA256SUMS"}]}
EOF

# 本地静态服务（只绑 127.0.0.1）
( cd "$TMP/srv" && exec python3 - "$API_PORT_FILE" <<'PY'
import socket, sys, threading, http.server, functools
port_file = sys.argv[1]
class H(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        # 模拟未认证 api.github.com 请求（不是本地 VIBE_ANCHOR_API_URL 那种地址）被限流。
        if "api.github.com" in self.headers.get("Host", "") or "/repos/" in self.path:
            self.send_response(403)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(b'{"message":"API rate limit exceeded"}')
            return
        if self.path == "/releases/latest":
            self.send_response(302)
            self.send_header("Location", "/tag/v9.9.9")
            self.end_headers()
            return
        if self.path.startswith("/tag/"):
            self.send_response(200)
            self.end_headers()
            return
        super().do_GET()

    # curl -I 走 HEAD：重定向解析用的是 HEAD 请求。
    def do_HEAD(self):
        if self.path == "/releases/latest":
            self.send_response(302)
            self.send_header("Location", "/tag/v9.9.9")
            self.end_headers()
            return
        if self.path.startswith("/tag/"):
            self.send_response(200)
            self.end_headers()
            return
        super().do_HEAD()
h = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(H, directory="."))
with open(port_file, "w") as f: f.write(str(h.server_address[1]))
h.serve_forever()
PY
) &
SERVER_PID=$!
for _ in $(seq 1 50); do
  [ -s "$API_PORT_FILE" ] && break
  sleep 0.1
done
[ -s "$API_PORT_FILE" ] || { echo "SKIP: 本地服务没起来"; exit 0; }
PORT="$(cat "$API_PORT_FILE")"
BASE="http://127.0.0.1:$PORT"

# 环境：所有覆盖都指向本地服务；HOME 放到临时目录，避免 install 动真实软链
export HOME="$TMP/home"
mkdir -p "$HOME/.local/bin"
export VIBE_ANCHOR_API_URL="$BASE/latest.json"
export VIBE_ANCHOR_RELEASE_BASE_URL="$BASE"
export VIBE_ANCHOR_TARGET="$TRIPLE"
unset VIBE_ANCHOR_BASE_URL VIBE_ANCHOR_BIN_PATH VIBE_ANCHOR_GITHUB_TOKEN GH_TOKEN GITHUB_TOKEN 2>/dev/null || true

# API 的 JSON 也放进静态服务目录，用真正的 HTTP 端点 /latest.json 访问
# （e2e 全程走真实网络栈，不依赖 curl 的 file:// 行为）。
cp "$TMP/latest.json" "$TMP/srv/latest.json"
cp "$TMP/latest-old.json" "$TMP/srv/latest-old.json"
export VIBE_ANCHOR_API_URL="$BASE/latest.json"

INSTALL_DIR="$TMP/inst"
mkdir -p "$INSTALL_DIR"
TARGET_BIN="$INSTALL_DIR/vibe-anchor"

# 起始二进制：真二进制（通过 --bin 覆盖，不碰当前可执行文件）
rm -f "$TARGET_BIN"
cp "$BIN" "$TARGET_BIN"
chmod 755 "$TARGET_BIN"

echo "== 1) --check：已是最新 / 有新版本"
out="$("$BIN" update --check --json 2>&1)"; rc=$?
if [ "$rc" = 2 ] && printf '%s' "$out" | grep -q 'update_available":true'; then
  ok "check 有新版本 → 退出 2"
else
  bad "check 有新版本期望退出 2，实际 $rc：$out"
fi
# API 指向旧版：已是最新（当前版本远大于 0.0.1）
VIBE_ANCHOR_API_URL="$BASE/latest-old.json" "$BIN" update --check --json >/dev/null 2>&1
rc=$?
if [ "$rc" = 0 ]; then ok "check 已是最新 → 退出 0"; else bad "check 已是最新期望退出 0，实际 $rc"; fi
# 复原
export VIBE_ANCHOR_API_URL="$BASE/latest.json"

echo "== 2) 真实下载 + 替换（最新版 9.9.9）"
out="$("$BIN" update --bin "$TARGET_BIN" 2>&1)"; rc=$?
ver="$("$TARGET_BIN" --version 2>&1)"
if [ "$rc" = 0 ] && printf '%s' "$ver" | grep -q "vibe-anchor 9.9.9" && printf '%s' "$out" | grep -q "SHA256 校验通过"; then
  ok "下载/校验/替换后 --version=9.9.9"
else
  bad "替换失败（rc=$rc, version=$ver）：$out"
fi
if [ -f "$TARGET_BIN.prev" ] && "$TARGET_BIN.prev" --version 2>/dev/null | grep -q "vibe-anchor"; then
  ok "旧版本备份为 vibe-anchor.prev"
else
  bad "旧版本没有备份（$TARGET_BIN.prev）"
fi
if printf '%s' "$out" | grep -q "INSTALLED-BY-FAKE"; then
  ok "替换后自动执行了新二进制的 install"
else
  bad "没有自动刷新 install：$out"
fi

echo "== 3) SHA256 不符必须中止且旧二进制不变"
VIBE_ANCHOR_API_URL="$BASE/latest.json" "$BIN" update --force --version 8.8.8 --bin "$TARGET_BIN" >"$TMP/badsum.log" 2>&1
rc=$?
ver="$("$TARGET_BIN" --version 2>&1)"
if [ "$rc" != 0 ] && grep -q "SHA256 校验失败" "$TMP/badsum.log" && printf '%s' "$ver" | grep -q "vibe-anchor 9.9.9"; then
  ok "坏校验和中止，二进制仍是 9.9.9"
else
  bad "坏校验和路径异常（rc=$rc, version=$ver）：$(cat "$TMP/badsum.log")"
fi

echo "== 4) 服务不可达 / 资产不存在 都要清晰报错"
VIBE_ANCHOR_API_URL="http://127.0.0.1:1/latest.json" "$BIN" update --check >"$TMP/net.log" 2>&1
rc=$?
if [ "$rc" != 0 ] && grep -q "失败" "$TMP/net.log"; then
  ok "API 不可达时退出非 0 且给出原因"
else
  bad "API 不可达没有报错（rc=$rc）：$(cat "$TMP/net.log")"
fi
VIBE_ANCHOR_RELEASE_BASE_URL="$BASE/nope" VIBE_ANCHOR_API_URL="$BASE/latest.json" \
  "$BIN" update --force --bin "$TARGET_BIN" >"$TMP/404.log" 2>&1
rc=$?
ver="$("$TARGET_BIN" --version 2>&1)"
if [ "$rc" != 0 ] && printf '%s' "$ver" | grep -q "vibe-anchor 9.9.9"; then
  ok "下载地址 404 时中止，二进制不变"
else
  bad "404 路径异常（rc=$rc, version=$ver）：$(cat "$TMP/404.log")"
fi

echo "== 5) VIBE_ANCHOR_BASE_URL 别名与 dry-run"
out="$(VIBE_ANCHOR_RELEASE_BASE_URL= VIBE_ANCHOR_BASE_URL="$BASE" "$BIN" update --dry-run --version 9.9.9 2>&1)"
if printf '%s' "$out" | grep -q "$BASE/v9.9.9/vibe-anchor-9.9.9-$TRIPLE.tar.gz"; then
  ok "VIBE_ANCHOR_BASE_URL 也生效，dry-run URL 正确"
else
  bad "VIBE_ANCHOR_BASE_URL 未生效：$out"
fi

echo "== 6) 匿名 API 被 403 限流：退回 releases/latest 重定向解析"
# 默认 API 地址（未设 VIBE_ANCHOR_API_URL）遇到 403 时，改用 VIBE_ANCHOR_LATEST_REDIRECT_URL
# 的 302 解析 tag —— 本地服务用自定义 handler 模拟 api.github.com 的限流响应。
# API 走本地服务的 /repos/... 路径（服务端对这类路径一律回 403，模拟限流），
# 重定向入口也指向本地服务，避免测试依赖真实 github.com。
VIBE_ANCHOR_API_URL="$BASE/repos/vibe-coding-labs/vibe-anchor/releases/latest" \
  VIBE_ANCHOR_LATEST_REDIRECT_URL="$BASE/releases/latest" \
  VIBE_ANCHOR_RELEASE_BASE_URL="$BASE" "$BIN" update --check --json >"$TMP/ratelimit.json" 2>&1
rc=$?
# 有新版本时 --check 的约定退出码是 2（与正常 API 路径一致）。
if [ "$rc" = 2 ] && grep -q '"tag":"v9.9.9"' "$TMP/ratelimit.json"; then
  ok "403 限流时退回重定向解析，仍拿到最新版本 v9.9.9"
else
  bad "403 兜底失败（rc=$rc）：$(cat "$TMP/ratelimit.json")"
fi

echo "update e2e: $pass passed, $fail failed"
[ "$fail" -eq 0 ]
