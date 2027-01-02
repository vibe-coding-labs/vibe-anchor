#!/usr/bin/env bash
# 自动更新并发加锁端到端（T4 验收 #4）：
#   用 127.0.0.1 上的本地服务模拟 GitHub Releases（归档响应故意延迟，拉宽持锁窗口），
#   对同一个目标二进制同时起 6 个 update 进程，验证：
#   1. 全部结束后目标二进制 --version 为新版本且可正常运行
#   2. 事件日志中 update.install 成功记录数不超过 1（实际恰好 1）
#   3. 状态目录没有 update.lock 残留
#   4. 提前占着新鲜 update.lock 时：update 返回「另一个更新正在进行」且目标二进制不变
#   5. 过期（mtime 超过 600 秒）的 update.lock 会被回收并正常升级
#
# 用法：bash tests/update_concurrency_e2e.sh [vibe-anchor 二进制路径]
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

TMP="$(mktemp -d "${TMPDIR:-/tmp}/va-upd-conc-e2e.XXXXXX")"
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

# 假 release：9.9.9 版可执行文件（--version 输出含 vibe-anchor；install 原样记录）。
make_release() {
  local version="$1"
  local tag="v$version" asset="vibe-anchor-$version-$TRIPLE.tar.gz"
  local d="$TMP/srv/$tag"
  mkdir -p "$d/pack/vibe-anchor-$version-$TRIPLE"
  cat > "$d/pack/vibe-anchor-$version-$TRIPLE/vibe-anchor" <<EOF
#!/bin/sh
case "\${1:-}" in
  --version) echo "vibe-anchor $version (new)" ;;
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

make_release "9.9.9"
cat > "$TMP/srv/latest.json" <<EOF
{"tag_name":"v9.9.9","assets":[{"name":"vibe-anchor-9.9.9-$TRIPLE.tar.gz"},{"name":"SHA256SUMS"}]}
EOF

# 本地静态服务：只绑 127.0.0.1；归档下载故意 sleep 0.6s，拉宽持锁窗口让并发进程真撞锁。
PORT_FILE="$TMP/port"
( cd "$TMP/srv" && exec python3 - "$PORT_FILE" <<'PY'
import sys, time, http.server, functools
port_file = sys.argv[1]
class H(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        if self.path.endswith(".tar.gz"):
            time.sleep(0.6)
        super().do_GET()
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

export HOME="$TMP/home"
mkdir -p "$HOME/.local/bin"
STATE="$TMP/state"
export VIBE_ANCHOR_STATE_DIR="$STATE"
export VIBE_ANCHOR_API_URL="$BASE/latest.json"
export VIBE_ANCHOR_RELEASE_BASE_URL="$BASE"
export VIBE_ANCHOR_TARGET="$TRIPLE"
export VIBE_ANCHOR_AUTO_UPDATE=0
unset VIBE_ANCHOR_BASE_URL VIBE_ANCHOR_BIN_PATH VIBE_ANCHOR_GITHUB_TOKEN GH_TOKEN GITHUB_TOKEN 2>/dev/null || true

TARGET_BIN="$TMP/inst/vibe-anchor"
mkdir -p "$TMP/inst"
# 起始二进制：真二进制（版本 0.2.0，远小于 9.9.9）
cp "$BIN" "$TARGET_BIN"
chmod 755 "$TARGET_BIN"
# 起始二进制被替换后，新二进制是假脚本，探测其 --version 不会再派生 tick（也无所谓，AUTO_UPDATE=0）。

count_installs() {
  local f="$1/events.log"
  [ -f "$f" ] || { echo 0; return; }
  grep -c '"event":"update.install"' "$f" || true
}

echo "== 1) 并发 6 个 update 打同一目标二进制（延迟服务拉宽持锁窗口）"
rm -f "$STATE/events.log" "$STATE/update.lock"
pids=""
for i in 1 2 3 4 5 6; do
  "$BIN" update --bin "$TARGET_BIN" --json >"$TMP/out-$i.log" 2>&1 &
  pids="$pids $!"
done
for p in $pids; do
  wait "$p" || true
done
ver="$("$TARGET_BIN" --version 2>&1)"
if printf '%s' "$ver" | grep -q "vibe-anchor 9.9.9"; then
  ok "全部结束后目标二进制 --version 为新版本（$ver）"
else
  bad "目标二进制不是新版本：$ver"
fi
# 新二进制可正常运行（不只是 --version：未知参数也正常退出 0）
if "$TARGET_BIN" smoke-ok >/dev/null 2>&1; then
  ok "新二进制可正常运行"
else
  bad "新二进制无法正常运行（smoke-ok 失败）"
fi
installs="$(count_installs "$STATE")"
if [ "$installs" = "1" ]; then
  ok "事件日志 update.install 成功记录恰好 1 条（≤ 1）"
elif [ "$installs" -le 1 ] && [ "$installs" -ge 1 ]; then
  ok "事件日志 update.install 成功记录 $installs 条（≤ 1）"
else
  bad "update.install 记录数异常：$installs（期望恰好 1 条，≤ 1）"
  for i in 1 2 3 4 5 6; do echo "--- out-$i ---"; cat "$TMP/out-$i.log"; done
fi
busy="$(grep -l '另一个更新正在进行' "$TMP"/out-*.log 2>/dev/null | wc -l | tr -d ' ')"
if [ "$busy" -ge 1 ]; then
  ok "并发争锁的进程给出了「另一个更新正在进行」提示（$busy 个）"
else
  bad "并发进程没有给出「另一个更新正在进行」提示（可能锁未生效）"
  for i in 1 2 3 4 5 6; do echo "--- out-$i ---"; cat "$TMP/out-$i.log"; done
fi
if [ ! -e "$STATE/update.lock" ]; then
  ok "状态目录无 update.lock 残留"
else
  bad "状态目录残留 update.lock：$(cat "$STATE/update.lock" 2>/dev/null)"
fi

echo "== 2) 新鲜 update.lock 被别的进程占用：提示忙碌且目标二进制不变"
cp "$BIN" "$TARGET_BIN.stuck"
chmod 755 "$TARGET_BIN.stuck"
printf 'pid=999999 token=manual-holder time=%s\n' "$(date +%s)" > "$STATE/update.lock"
before="$(sha256_of "$TARGET_BIN.stuck")"
VIBE_ANCHOR_BIN_PATH="$TARGET_BIN.stuck" "$BIN" update --bin "$TARGET_BIN.stuck" >"$TMP/busy.log" 2>&1
rc=$?
after="$(sha256_of "$TARGET_BIN.stuck")"
if [ "$rc" != 0 ] && grep -q "另一个更新正在进行" "$TMP/busy.log" && [ "$before" = "$after" ]; then
  ok "持锁时 update 返回「另一个更新正在进行」，目标二进制未被改动"
else
  bad "持锁路径异常（rc=$rc, before=$before, after=$after）：$(cat "$TMP/busy.log")"
fi
if [ -e "$STATE/update.lock" ] && grep -q "token=manual-holder" "$STATE/update.lock"; then
  ok "别人持有的锁未被误删/误改"
else
  bad "别人持有的锁被删改：$(cat "$STATE/update.lock" 2>/dev/null)"
fi

echo "== 3) 超过 600 秒的过期 update.lock 被回收后正常升级"
# 造一个 mtime 很旧（now - 700s）的残留锁（内容任意，模拟崩溃残留）
printf 'pid=1 token=stale-old time=1\n' > "$STATE/update.lock"
python3 - "$STATE/update.lock" <<'PY'
import os, sys, time
p = sys.argv[1]
t = time.time() - 700
os.utime(p, (t, t))
PY
rm -f "$STATE/events.log"
VIBE_ANCHOR_BIN_PATH="$TARGET_BIN.stuck" "$BIN" update --bin "$TARGET_BIN.stuck" >"$TMP/stale.log" 2>&1
rc=$?
ver2="$("$TARGET_BIN.stuck" --version 2>&1)"
if [ "$rc" = 0 ] && printf '%s' "$ver2" | grep -q "vibe-anchor 9.9.9" \
   && [ ! -e "$STATE/update.lock" ]; then
  ok "过期锁被回收并成功升级到 9.9.9，结束后无锁残留"
else
  bad "过期锁路径异常（rc=$rc, ver=$ver2, lock=$(cat "$STATE/update.lock" 2>/dev/null)）：$(cat "$TMP/stale.log")"
fi
if [ "$(count_installs "$STATE")" = "1" ]; then
  ok "过期锁路径成功升级记录恰好 1 条"
else
  bad "过期锁路径 update.install 记录数异常：$(count_installs "$STATE")"
fi

echo "update concurrency e2e: $pass passed, $fail failed"
if [ "$fail" -eq 0 ]; then
  echo "PASS: update concurrency e2e ok"
fi
[ "$fail" -eq 0 ]
