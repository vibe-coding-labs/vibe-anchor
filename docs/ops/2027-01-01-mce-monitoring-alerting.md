# local-server-001 MCE 复发监控告警方案与「能否彻底修复」结论

- 日期：2027-01-01
- 适用主机：`local-server-001`（192.168.1.83，AMD Ryzen 9 5950X，ASUS TUF GAMING X570-PLUS (WI-FI)，BIOS 4204）
- 看门狗宿主：`local-server-002`（192.168.1.90）
- 根因报告：[2027-01-01-repeated-reboot-mce-rootcause.md](../audits/2027-01-01-repeated-reboot-mce-rootcause.md)
- 缓解手册：[2027-01-01-mce-core5-mitigation-runbook.md](2027-01-01-mce-core5-mitigation-runbook.md)

## 1. 结论：后面还会出现吗？能彻底修复吗？

**分两层回答：**

1. **软件侧已做的修复能显著降低概率，但不能 100% 保证根治。**
   - 已做的：隔离故障物理核 core 5（cpu5/cpu21 离线，`cpu-core5-isolate.service` 每次开机强制执行）、rasdaemon 持续记录 MCE、内核 7.0.0-44 → 7.0.0-56 与固件升级（下次重启生效）。
   - 为什么不能保证：本次故障是 **MC5 Bank 5 不可纠正错误（UC=1）触发 AMD data fabric sync flood** 硬件强制复位——属于 CPU/主板/供电/BIOS 层的问题，软件只能把故障核从调度里拿掉、避免它继续被使用；如果根因涉及 **CPU 其它核、内存通道、主板供电或旧 BIOS 的 AGESA**，隔离 core 5 挡不住另一次 sync flood。
   - 观察证据：自 2026-12-31 21:52 隔离并启动以来，当前 boot 仅 1 条启动残留 MCE（对上一崩溃的补报），无运行期新增 MCE、无重启。

2. **彻底修复的路径在硬件/固件层，按投入从低到高：**
   - **升级 BIOS**（BIOS 4204 / 2022-02 已相当旧；ASUS 后续版本含新 AGESA，AMD 对 5950X 的 MCE / sync flood 有多轮修复），需在机房用 EZ Flash 刷写；
   - 若隔离后仍出现 **新的 `Machine Check: 0 Bank 5` 或其它 CPU/Bank**：更换 CPU 或走 RMA（5950X 仍在常见质保期内），同时排查内存条/插槽与主板供电；
   - 若只出现「整机死机/重启但开机日志无 reset reason/MCE 行」：转查内存（MemTest86）、电源、主板。

3. **「下次再发生时我们自己能知道」——已通过下面第 2 节的三层监控 + 飞书群告警落地，不依赖人工翻日志。**

## 2. 监控与埋点架构（已部署并实测）

| 层 | 位置 | 组件 | 频率 | 作用 |
|---|---|---|---|---|
| L1 内核记录 | 001 | `rasdaemon`（`/var/lib/rasdaemon/ras-mc_event.db`） | 事件驱动 | 持久化所有 MCE/Memory/PCIe AER 事件，`sudo ras-mc-ctl --summary/--errors` 可查（journald 只留 8 个 boot，rasdaemon 不轮转丢失） |
| L2 本机巡检 | 001 | `mce-watch.timer` → `mce-watch.service` → `/usr/local/bin/mce-watch.sh` | 开机 30s 后 + 每 2 分钟 | 判定：①非干净关机/硬复位重启（boot_id 变化 + 无 clean-shutdown 标记）并提取开机日志的 `Previous system reset reason [0x..]` 与 `Machine Check: 0 Bank`（CPU/Bank/status）；②运行期（boot 后 180s 外）新增 MCE 行；③cpu5/cpu21 被重新 online（隔离失效） |
| L2b 干净关机标记 | 001 | `mce-watch-clean-shutdown.service` → `/usr/local/bin/mce-watch.sh --mark-clean` | 每次正常关机/重启时 | 写 `boot_id` 到 `/var/lib/mce-watch/clean-shutdown.json`，用来把「人为正常重启」和「sync flood 硬复位」区分开；只有标记缺失才会判为异常重启 |
| L3 外部看门狗 | 002 | `mce-peer-watch.timer` → `mce-peer-watch.service` → `~/.local/bin/mce-peer-watch.sh` | 每 1 分钟 | 001 死机或重启中时本机 timer 发不出告警：002 通过 SSH 拉 001 快照，检测 001 SSH 不可达、boot_id 变化（重启）、开机日志 reset reason/MCE、001 本机 `mce-watch.timer` 掉线、cpu5/21 在线；恢复后补发恢复/重启报告 |
| 通知通道 | 001+002 | 飞书群机器人（`~/.config/aigchub/feishu.env`，HMAC-SHA256 签名） | 告警触发时 | 卡片直达飞书群；同 boot 同类型只发一次，跨重启保留去重状态；日志/状态绝不写 webhook URL 或 secret 明文 |

### 告警类型一览

| kind | 触发条件 | 模板色 | 去重 key |
|---|---|---|---|
| `reboot` | boot_id 变化且（无 clean 标记 或 开机日志有 reset reason/MCE） | red | `reboot:<新boot_id>` |
| `runtime-mce` | 当前 boot 运行期（boot_epoch+180s 之后）MCE 行数增加 | red | `runtime-mce:<boot_id>:<累计条数>` |
| `core-online` | cpu5 或 cpu21 的 `online` 不为 0 | orange | `core-online:<boot_id>:<cpu>` |
| `unreachable`（002） | 002 SSH 到 001 失败/超时 | red | `unreachable` |
| `timer-down`（002） | 001 上 `systemctl is-active mce-watch.timer` != active | orange | `timer-down:<boot_id>` |
| `recovered`（002） | 001 恢复可达且 boot_id 未变 | blue | `recovered:<boot_id>:<不可达起始ts>` |

### 部署位置速查

- 001：`/usr/local/bin/mce-watch.sh`、`/etc/systemd/system/mce-watch.{service,timer}`、`/etc/systemd/system/mce-watch-clean-shutdown.service`；状态 `/var/lib/mce-watch/{state.json,clean-shutdown.json,run.log}`；单元源文件 `/home/cc11001100/local-ops/mce-watch/`
- 002：`~/.local/bin/mce-peer-watch.sh`、`/etc/systemd/system/mce-peer-watch.{service,timer}`；状态 `~/.local/state/mce-peer-watch/{state.json,run.log}`；单元源文件 `/home/cc11001100/local-ops/mce-peer/`（001 侧）
- 仓库源文件：`scripts/mce-watch.sh`、`scripts/mce-peer-watch.sh`（自检 `--self-test` 可离线验证全部判定）

## 3. 收到告警后怎么处理

**`reboot` / `unreachable`（最严重）：**

1. 登录 001（或看 002 补发的重启报告里的 boot_id/uptime），确认是否刚硬复位；
2. 看开机日志里的 MCE 明细：CPU 号、Bank 号、status、复位原因码：
   ```bash
   sudo journalctl -k -b 0 --no-pager | grep -E 'Previous system reset reason|Machine Check|PROCESSOR'
   ```
3. 对照判定：
   - 仍是 **CPU 5 / CPU 21 / Bank 5 / 0x08000800**：说明隔离未挡住，记录后按 runbook 升级 BIOS / 走 CPU RMA；
   - **其它 CPU 或其它 Bank**：故障面扩大，立即记录完整 MCE 行并安排硬件更换；
   - 没有 reset reason/MCE 行：转查内存/电源/主板；
4. 更新根因报告或给报告追加一条时间线记录（日期、boot_id、MCE 明细）。

**`runtime-mce`：** 说明当前 boot 期间运行中的核又报 MCE。立即记录 `PROCESSOR`/`ADDR`/`MISC`/`IPID` 行，并评估是否要把该 CPU 相邻物理核也隔离或尽快停机换件。

**`core-online`：** 隔离失效。在 001 执行 `bash /usr/local/bin/cpu-core5-isolate.sh` 并检查 `systemctl status cpu-core5-isolate.service`、`journalctl -u cpu-core5-isolate`，确认服务没有被 disable。

**`timer-down`：** 到 001 执行 `sudo systemctl restart mce-watch.timer`，并看 `journalctl -u mce-watch -n 30` 找失败原因。

## 4. 自测与日常核对命令

```bash
# 001 本机监控自检（17 项 PASS）
bash /home/cc11001100/github/vibe-coding-labs/vibe-anchor/scripts/mce-watch.sh --self-test
# 002 外部看门狗自检（18 项 PASS）
ssh cc11001100@192.168.1.90 'bash ~/.local/bin/mce-peer-watch.sh --self-test'
# 查状态 / 日志
ssh cc11001100@192.168.1.90 'bash ~/.local/bin/mce-peer-watch.sh --status; tail -5 ~/.local/state/mce-peer-watch/run.log'
cat /var/lib/mce-watch/state.json; tail -5 /var/lib/mce-watch/run.log
# 飞书通道测试（发一条测试卡片）
bash /usr/local/bin/mce-watch.sh --test-notify
ssh cc11001100@192.168.1.90 'bash ~/.local/bin/mce-peer-watch.sh --test-notify'
# 只看将要告警什么、不发送不落盘
bash /usr/local/bin/mce-watch.sh --dry-run
```

> 凭据安全：`feishu.env`（600 权限）只在本机被读取，日志/状态/告警卡片都不含 webhook URL 或 secret 明文；脚本自检含专门的泄漏检查场景。
