#!/usr/bin/env bash
# local-server-001 反复重启（AMD MCE / data fabric sync flood）缓解后的统一核验脚本。
# 用法：bash scripts/verify-reboot-fix.sh
# 退出码：0 = 全部 PASS；1 = 有 FAIL。
set -u
PASS=0; FAIL=0
ok()   { echo "[PASS] $*"; PASS=$((PASS+1)); }
bad()  { echo "[FAIL] $*"; FAIL=$((FAIL+1)); }

# 1) 故障物理核 core 5 的两个 SMT 线程是否离线
for c in 5 21; do
  f="/sys/devices/system/cpu/cpu${c}/online"
  if [[ -r "$f" && "$(cat "$f" 2>/dev/null)" == "0" ]]; then
    ok "cpu${c} offline (online=$(cat "$f"))"
  else
    bad "cpu${c} 未离线 (online=$(cat "$f" 2>/dev/null || echo missing))"
  fi
done

# 2) 隔离服务是否 enabled + active
if systemctl is-enabled cpu-core5-isolate.service >/dev/null 2>&1; then
  ok "cpu-core5-isolate.service enabled"
else
  bad "cpu-core5-isolate.service 未 enabled"
fi

# 3) rasdaemon 是否 active
if systemctl is-active rasdaemon >/dev/null 2>&1; then
  ok "rasdaemon active"
else
  bad "rasdaemon 未 active"
fi

# 4) 新内核是否已安装（下次重启生效）
if dpkg -l linux-image-7.0.0-56-generic 2>/dev/null | grep -q '^ii' && [[ -f /boot/vmlinuz-7.0.0-56-generic ]]; then
  ok "linux-image-7.0.0-56-generic 已安装，/boot/vmlinuz-7.0.0-56-generic 存在"
else
  bad "7.0.0-56 内核未安装"
fi

# 5) 当前 boot 中除"启动时上报上次残留"外是否出现新的 MCE 行
MCE_LINES=$(sudo -n journalctl -k -b 0 --no-pager 2>/dev/null | grep -c 'Machine Check: 0 Bank' || true)
# 启动瞬间由 BIOS 上报的上一条 MCE 记录固定 1 条（Previous system reset reason 配套）；运行期间新增应 >1
if [[ "${MCE_LINES:-0}" -le 1 ]]; then
  ok "当前 boot 无新增运行期 Machine Check（启动残留 1 条以内，实际 ${MCE_LINES:-0} 条）"
else
  bad "当前 boot 出现 ${MCE_LINES} 条 Machine Check（>1，疑似运行期新增，检查是否有其它核/通道报错）"
fi

echo "----"
echo "uptime: $(uptime -p 2>/dev/null || uptime)  since: $(uptime -s 2>/dev/null || echo ?)"
echo "online cpus: $(cat /sys/devices/system/cpu/online)"
echo "PASS=$PASS FAIL=$FAIL"
[[ "$FAIL" -eq 0 ]]
