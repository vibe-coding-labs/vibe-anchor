#!/usr/bin/env bash
# 自动更新（后台 tick）端到端：用 127.0.0.1 上的本地静态服务模拟 GitHub Releases，
# 走真实 HTTP（curl）验证 `vibe-anchor _tick`（即 `vc _tick` / systemd update.timer）的五条路径：
#   1. 首次 tick 自动检查 → 发现新版本 → 自动下载、SHA256 校验、备份 .prev、替换目标二进制，
#      且 update-check.json 记录 latest 为新版本
#   1b. 崩溃残留的过期 update-tick.lock 被回收：普通命令启动派生的后台 tick 仍能自动升级
#   2. 未到间隔（刚检查过）→ 不再发请求、不改状态
#   3. 开关关闭（VIBE_ANCHOR_AUTO_UPDATE=0）→ 零请求、不写状态文件
#   4. 网络失败 → 退出 0、状态里带 error、目标二进制原封不动（不阻塞、不破坏）
#   5. auto_install=false → 只提示新版本，不替换
#
# 服务端目录结构模仿 release：
#   <base>/<tag>/vibe-anchor-<ver>-<triple>.tar.gz
#   <base>/<tag>/SHA256SUMS
#   <api>            releases/latest 的 JSON
#
# 用法：bash tests/auto_update_e2e.sh [vibe-anchor 二进制路径]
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
BIN="$(cd "$(dirname "$BIN")" && pwd)/$(basename "$BIN")"

pass=0 fail=0
ok() { pass=$((pass + 1)); echo "  ✓ $1"; }
bad() { fail=$((fail + 1)); echo "  ✗ $1"; }

TMP="$(mktemp -d "${TMPDIR:-/tmp}/va-auto-upd-e2e.XXXXXX")"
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

# 假 release 里的「新版本」可执行文件：--version 报 9.9.9，install 原样记录调用。
make_release() {
  local version="$1"
  local tag="v$version" asset="vibe-anchor-$version-$TRIPLE.tar.gz"
  local d="$TMP/srv/$tag"
  mkdir -p "$d/pack/vibe-anchor-$version-$TRIPLE"
  cat > "$d/pack/vibe-anchor-$version-$TRIPLE/vibe-anchor" <<EOF
#!/bin/sh
case "\${1:-}" in
  --version) echo "vibe-anchor $version (auto)" ;;
  install) echo "INSTALLED-BY-FAKE \$(dirname "\$0")" ;;
  *) echo "fake $version \$*" ;;
esac
exit 0
EOF
  chmod 755 "$d/pack/vibe-anchor-$version-$TRIPLE/vibe-anchor"
  tar -C "$d/pack" -czf "$d/$asset" "vibe-anchor-$version-$TRIPLE"
  rm -rf "$d/pack"
  ( cd "$d" && sha256_of "$asset" | awk -v n="$asset" '{print $1"  "n}' > SHA256SUMS )
}
make_release 9.9.9
mkdir -p "$TMP/srv"
cat > "$TMP/srv/latest.json" <<EOF
{"tag_name":"v9.9.9","assets":[{"name":"vibe-anchor-9.9.9-$TRIPLE.tar.gz"},{"name":"SHA256SUMS"}]}
EOF

# 本地静态服务（只绑 127.0.0.1）；每个 GET 追加一行到 req.log，用来断言「没发请求」。
PORT_FILE="$TMP/port"
REQ_LOG="$TMP/req.log"
: > "$REQ_LOG"
( cd "$TMP/srv" && exec python3 - "$PORT_FILE" "$REQ_LOG" <<'PY'
import sys, http.server, functools
port_file, req_log = sys.argv[1], sys.argv[2]
class H(http.server.SimpleHTTPRequestHandler):
    def log_message(self, fmt, *a):
        with open(req_log, "a") as f:
            f.write(self.command + " " + self.path + "\n")
    def log_error(self, fmt, *a):
        pass
h = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(H, directory="."))
with open(port_file, "w") as f: f.write(str(h.server_address[1]))
h.serve_forever()
PY
) &
SERVER_PID=$!
for _ in $(seq 1 50); do
  [ -s "$PORT_FILE" ] && break
  sleep 0.1
done
[ -s "$PORT_FILE" ] || { echo "SKIP: 本地服务没起来"; exit 0; }
PORT="$(cat "$PORT_FILE")"
BASE="http://127.0.0.1:$PORT"

STATE="$TMP/state"
mkdir -p "$STATE" "$TMP/home" "$TMP/inst"
export HOME="$TMP/home"
unset VIBE_ANCHOR_AUTO_UPDATE VIBE_ANCHOR_UPDATE_INTERVAL_HOURS VIBE_ANCHOR_GITHUB_TOKEN GH_TOKEN GITHUB_TOKEN 2>/dev/null || true
export VIBE_ANCHOR_STATE_DIR="$STATE"
export VIBE_ANCHOR_API_URL="$BASE/latest.json"
export VIBE_ANCHOR_RELEASE_BASE_URL="$BASE"
export VIBE_ANCHOR_TARGET="$TRIPLE"

TARGET_BIN="$TMP/inst/vibe-anchor"
reset_bin() {
  rm -f "$TARGET_BIN" "$TARGET_BIN.prev"
  cp "$BIN" "$TARGET_BIN"
  chmod 755 "$TARGET_BIN"
  # 替换后的 Linux 二进制约 30MB，cp 立刻返回新 shell 可能还读到旧 inode 的页；
  # 显式同步一次，保证后续 --version 读到的是刚拷进来的内容。
  sync
}
reset_bin
export VIBE_ANCHOR_BIN_PATH="$TARGET_BIN"

reqs() { wc -l < "$REQ_LOG" | tr -d ' '; }
# 最后一次 JSON（tick 的提示行可能混在 stdout 里）
json_out() { printf '%s\n' "$1" | grep -o '{"ok".*}' | tail -1; }

echo "== 1) 首次 tick：自动检查 + 自动安装 9.9.9"
before="$(reqs)"
out="$("$BIN" _tick --json 2>&1)"; rc=$?
after="$(reqs)"
j="$(json_out "$out")"
ver="$(VIBE_ANCHOR_AUTO_UPDATE=0 "$TARGET_BIN" --version 2>&1)"
if [ "$rc" = 0 ] && [ "$after" -gt "$before" ] && printf '%s' "$j" | grep -q '"checked":true' \
   && printf '%s' "$j" | grep -q '"update_available":true' && printf '%s' "$ver" | grep -q "vibe-anchor 9.9.9"; then
  ok "首次 tick 请求了 API 并自动安装到 9.9.9"
else
  bad "首次 tick 异常（rc=$rc, reqs $before→$after, ver=$ver）：$out"
fi
if [ -f "$TARGET_BIN.prev" ] && VIBE_ANCHOR_AUTO_UPDATE=0 "$TARGET_BIN.prev" --version 2>/dev/null | grep -q "vibe-anchor 0.2.0"; then
  ok "安装前旧版本备份为 .prev（0.2.0）"
else
  bad ".prev 备份缺失或内容不对"
fi
if [ -f "$STATE/update-check.json" ] && grep -q '"checked":true' "$STATE/update-check.json"; then
  ok "检查状态落到 update-check.json"
else
  bad "update-check.json 缺失或未写 checked:true"
fi
# T7 #1：状态文件必须把 latest 记录为假 release 的新版本号 9.9.9（不是空串/旧值）
if [ -f "$STATE/update-check.json" ] && grep -q '"latest":"9.9.9"' "$STATE/update-check.json"; then
  ok "update-check.json 记录 latest 为新版本 9.9.9"
else
  bad "update-check.json 未记录 latest=9.9.9：$(cat "$STATE/update-check.json" 2>/dev/null)"
fi

echo "== 1b) 过期 update-tick.lock 被回收后，普通命令派生的后台 tick 自动完成升级"
# 模拟上次 tick 崩溃留下的锁（mtime 早于 600 秒）：普通命令启动 → spawn_background_if_due → 后台 _tick → 回收过期锁 → 升级。
rm -f "$STATE/update-check.json" "$STATE/events.log" "$STATE/update-tick.lock" "$STATE/update.lock"
reset_bin
printf 'pid=1 token=stale-tick time=1\n' > "$STATE/update-tick.lock"
python3 - "$STATE/update-tick.lock" <<'PY'
import os, sys, time
p = sys.argv[1]
t = time.time() - 700
os.utime(p, (t, t))
PY
# 普通命令（非 update、非 _tick）：自动更新默认开启，到期就派生后台 tick。
VIBE_ANCHOR_AUTO_UPDATE=1 "$BIN" --version >/dev/null 2>&1
upgraded=0
for _ in $(seq 1 60); do
  if VIBE_ANCHOR_AUTO_UPDATE=0 "$TARGET_BIN" --version 2>/dev/null | grep -q "vibe-anchor 9.9.9"; then
    upgraded=1
    break
  fi
  sleep 0.2
done
ver="$(VIBE_ANCHOR_AUTO_UPDATE=0 "$TARGET_BIN" --version 2>&1)"
if [ "$upgraded" = 1 ] && printf '%s' "$ver" | grep -q "vibe-anchor 9.9.9"; then
  ok "过期 update-tick.lock 被回收，后台 tick 自动升级到 9.9.9（$ver）"
else
  bad "过期 update-tick.lock 下后台 tick 未完成升级（ver=$ver，状态=$(cat "$STATE/update-check.json" 2>/dev/null)）"
fi
if [ ! -e "$STATE/update-tick.lock" ] || ! grep -q 'token=stale-tick' "$STATE/update-tick.lock" 2>/dev/null; then
  ok "过期 update-tick.lock 已被回收（无旧 token 残留）"
else
  bad "过期 update-tick.lock 仍残留：$(cat "$STATE/update-tick.lock" 2>/dev/null)"
fi

echo "== 2) 未到间隔：不再发请求"
before="$(reqs)"
out="$("$BIN" _tick --json 2>&1)"; rc=$?
after="$(reqs)"
j="$(json_out "$out")"
if [ "$rc" = 0 ] && [ "$after" = "$before" ] && printf '%s' "$j" | grep -q '"checked":false'; then
  ok "刚检查过，未到 24h：0 次请求、checked=false（reqs 仍为 $after）"
else
  bad "未到间隔却发了请求（reqs $before→$after）：$out"
fi

echo "== 3) 开关关闭：零请求、不写状态"
rm -f "$STATE/update-check.json"
reset_bin
before="$(reqs)"
out="$(VIBE_ANCHOR_AUTO_UPDATE=0 "$BIN" _tick --json 2>&1)"; rc=$?
after="$(reqs)"
j="$(json_out "$out")"
if [ "$rc" = 0 ] && [ "$after" = "$before" ] && [ ! -f "$STATE/update-check.json" ] \
   && printf '%s' "$j" | grep -q '"enabled":false'; then
  ok "VIBE_ANCHOR_AUTO_UPDATE=0：0 次请求、无状态文件、enabled=false"
else
  bad "关闭开关后仍活跃（reqs $before→$after, state=$([ -f "$STATE/update-check.json" ] && echo 有 || echo 无))：$out"
fi
ver="$(VIBE_ANCHOR_AUTO_UPDATE=0 "$TARGET_BIN" --version 2>&1)"
if printf '%s' "$ver" | grep -q "vibe-anchor 0.2.0"; then
  ok "开关关闭时目标二进制保持原样"
else
  bad "开关关闭时二进制被动了：$ver"
fi

echo "== 4) 网络失败：退出 0、记 error、不破坏"
# 说明：本脚本里所有对 $TARGET_BIN 的 --version 探测都带 VIBE_ANCHOR_AUTO_UPDATE=0，
# 否则这些「普通命令」在启动时会按设计派生后台 tick（当前进程只做节流器），
# 干扰对状态文件的断言。真正要测的 tick 都是直接跑 `$BIN _tick`（它自己不再派生）。
rm -f "$STATE/update-check.json"
reset_bin
out="$(VIBE_ANCHOR_API_URL="http://127.0.0.1:1/latest.json" "$BIN" _tick --json 2>&1)"; rc=$?
j="$(json_out "$out")"
ver="$(VIBE_ANCHOR_AUTO_UPDATE=0 "$TARGET_BIN" --version 2>&1)"
if [ "$rc" = 0 ] && grep -q '失败' "$STATE/update-check.json" \
   && printf '%s' "$j" | grep -q '"checked":true' \
   && printf '%s' "$ver" | grep -q "vibe-anchor 0.2.0"; then
  ok "API 不可达：tick 退出 0、状态记录失败原因、二进制不变"
else
  bad "失败路径异常（rc=$rc, ver=$ver, state=$(cat "$STATE/update-check.json" 2>/dev/null)）：$out"
fi
# 失败也节流：紧接着再 tick 一次不应再请求（避免网络故障时狂试）。
before="$(reqs)"
again="$(VIBE_ANCHOR_API_URL="http://127.0.0.1:1/latest.json" "$BIN" _tick --json 2>&1)"; rc2=$?
after="$(reqs)"
if [ "$rc2" = 0 ] && [ "$after" = "$before" ] && printf '%s' "$(json_out "$again")" | grep -q '"checked":false'; then
  ok "失败后同样节流：再次 tick 0 请求、checked=false"
else
  bad "失败后没有节流（reqs $before→$after）：$again"
fi

echo "== 5) auto_install=false：只提示，不替换"
cat > "$TMP/cfg.toml" <<'EOF'
[update]
enabled = true
interval_hours = 24
auto_install = false
EOF
rm -f "$STATE/update-check.json"
reset_bin
before="$(reqs)"
out="$(VIBE_ANCHOR_CONFIG="$TMP/cfg.toml" "$BIN" _tick --json 2>&1)"; rc=$?
after="$(reqs)"
j="$(json_out "$out")"
ver="$(VIBE_ANCHOR_AUTO_UPDATE=0 "$TARGET_BIN" --version 2>&1)"
if [ "$rc" = 0 ] && [ "$after" -gt "$before" ] && printf '%s' "$j" | grep -q '"update_available":true' \
   && printf '%s' "$out" | grep -q "已关闭自动安装" \
   && printf '%s' "$ver" | grep -q "vibe-anchor 0.2.0"; then
  ok "auto_install=false：检查到新版本并提示，二进制未替换"
else
  bad "auto_install=false 路径异常（rc=$rc, ver=$ver）：$out"
fi

echo "auto update e2e: $pass passed, $fail failed"
[ "$fail" -eq 0 ]
