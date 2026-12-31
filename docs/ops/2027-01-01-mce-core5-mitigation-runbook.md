# local-server-001 反复重启缓解与恢复手册（MCE / sync flood）

- 日期：2027-01-01
- 适用主机：`local-server-001`（192.168.1.83，ASUS TUF GAMING X570-PLUS (WI-FI)，BIOS 4204）
- 根因报告见 [2027-01-01-repeated-reboot-mce-rootcause.md](../audits/2027-01-01-repeated-reboot-mce-rootcause.md)
- 复发监控与告警方案见 [2027-01-01-mce-monitoring-alerting.md](2027-01-01-mce-monitoring-alerting.md)（mce-watch / mce-peer-watch / 飞书告警 / 自测命令）

## 已实施的软件侧缓解（2027-01-01）

| 项 | 内容 | 状态 |
|---|---|---|
| 故障核隔离 | `/usr/local/bin/cpu-core5-isolate.sh` + `/etc/systemd/system/cpu-core5-isolate.service`（enabled，开机 oneshot），把 cpu5 / cpu21（同一物理核 core 5 的 SMT 兄弟线程）`online` 置 0 | 已生效：`cpu5/online=0`、`cpu21/online=0`，`nproc 32 → 30` |
| MCE 可观测 | `rasdaemon 0.8.0-2`（enabled、active），持久化到 `/var/lib/rasdaemon`，`ras-mc-ctl --summary/--errors` 可查 | 已安装 |
| 重启后核对脚本 | `/usr/local/bin/mce-health-check.sh`（当前 boot 的 reset reason / MCE、cpu5/21 状态、rasdaemon 摘要） | 已安装，运行 rc=0 |
| 统一核验脚本 | 仓库 `scripts/verify-reboot-fix.sh`（6 项 PASS/FAIL，退出码 0 才通过） | 已运行 PASS=6 FAIL=0 |
| 内核/固件升级 | `linux-image-generic-hwe-24.04` 7.0.0-44 → 7.0.0-56；`linux-headers-generic-hwe-24.04`；`linux-firmware` → 0ubuntu3.1；`linux-base` → 4.5ubuntu9+24.04.2 | 已安装，下次重启由 GRUB 默认项（7.0.0-56-generic）生效；7.0.0-44 保留可回滚 |

> 说明：隔离 core 5 后，下次此时段内不会再在该核上执行；下次重启会自动进入 7.0.0-56 内核并再次执行隔离服务。

## 每次重启后核对（例行）

```bash
bash /home/cc11001100/github/vibe-coding-labs/vibe-anchor/scripts/verify-reboot-fix.sh
# 或单独看当前 boot 的 MCE/reset reason：
sudo journalctl -k -b 0 --no-pager | grep -E 'Previous system reset reason|Machine Check'
bash /usr/local/bin/mce-health-check.sh
sudo ras-mc-ctl --summary
```

判读标准：

- `Previous system reset reason [0x08000800]` 若出现在下一次 boot 的内核日志开头，说明复位前仍发生了 sync flood（可能来自其他核/通道）——不要忽略，立即记录 MCE 行（CPU/Bank/status/ADDR）。
- 当前 boot 启动瞬间看到 1 条历史残留 MCE 属正常（这是对"上一次崩溃"的补报）；**运行期间新增** Machine Check（当前 boot 计数 >1）才是新故障。
- `verify-reboot-fix.sh` 出现 FAIL 时按下方对应项处理。

## 回滚步骤

1. 恢复故障核（⚠ 仅用于验证或排查，恢复后故障核重新上线，sync flood 风险回来）：

   ```bash
   sudo systemctl disable --now cpu-core5-isolate.service
   echo 1 | sudo tee /sys/devices/system/cpu/cpu5/online
   echo 1 | sudo tee /sys/devices/system/cpu/cpu21/online
   # 或者临时禁用到下次启动：
   sudo rm -f /etc/systemd/system/multi-user.target.wants/cpu-core5-isolate.service
   sudo systemctl daemon-reload
   ```

2. 回滚内核到 7.0.0-44：GRUB 启动界面选 `Advanced options for Ubuntu → Ubuntu, with Linux 7.0.0-44-generic`；7.0.0-44 仍保留在 `/boot`，无需重装。
3. 回滚内核包（可选）：

   ```bash
   sudo apt-get install -y linux-image-generic-hwe-24.04=7.0.0-44.44~24.04.1 linux-headers-generic-hwe-24.04=7.0.0-44.44~24.04.1
   sudo apt-mark hold linux-image-generic-hwe-24.04 linux-headers-generic-hwe-24.04
   ```

4. 停用 rasdaemon：`sudo systemctl disable --now rasdaemon`（不影响系统，仅失去 MCE 记录）。

## 未完成、必须在机房/本机操作的事项

1. **升级 BIOS（强烈建议）**：当前 BIOS 4204 / 2022-02-25，远落后于 ASUS TUF GAMING X570-PLUS (WI-FI) 最新版本（含新 AGESA；AMD 对 Ryzen 5950X 的 MCE / data fabric sync flood 有多轮修复）。从 ASUS 官网下载对应型号最新 BIOS，用 EZ Flash 在 BIOS 内更新（无需 Windows）；更新后确认 `sudo dmidecode -s bios-version`。
2. **硬件处理**：MC5 Bank 5 是不可纠正（UC=1）错误；隔离 core 5 只是软件缓解。若后续 boot 日志中仍出现新的 `Machine Check: 0 Bank 5`（或其他 Bank / 其他核），说明故障不限于 core 5 或隔离无效，需走 CPU 更换/RMA（5950X 仍在常见质保期内）或检查内存/主板插槽与供电。
3. **观察窗口**：隔离后至少观察 24～72 小时，期间 `journalctl --list-boots` 的 boot 数应保持不变（除非有人为升级重启）。若再出现 sync flood，按"每次重启后核对"记录完整 MCE 行。

## 附：本次排查中发现的噪音服务（不导致整机重启）

- `ssh-tunnel-aigchub.service`：反向隧道 `-NR 30022:localhost:22 root@8.130.35.126` 因远端 `remote port forwarding failed for listen port 30022` 反复重启（restart counter 753）。与整机重启无关，但会持续刷 journald 日志；可联系远端清理占用 30022 的旧会话，或调整脚本（本次未改动，避免影响远端隧道）。
- `open-iast-console.service`：调查期间确实观察到 restart counter 3371+ 且 exit-code 1 的失败循环，后续已不在 systemd 中（被清理/移除）；与整机重启无关。
