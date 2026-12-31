# local-server-001 反复重启根因报告（AMD MCE / data fabric sync flood）

- 日期：2027-01-01
- 主机：`local-server-001`（192.168.1.83）
- 平台：ASUS TUF GAMING X570-PLUS (WI-FI)，BIOS 4204（2022-02-25），AMD Ryzen 9 5950X（16C/32T，family 0x19 model 0x21 stepping 0x0）
- 系统：Ubuntu 24.04.3 LTS，内核 `7.0.0-44-generic`，微码已 early 更新 `0x0a201016 → 0x0a20102e`（amd64-microcode 3.20251202.1）

## 结论

**机器确实在反复重启，且根因是硬件级不可纠正 Machine Check（MCE）。**

故障固定发生在 **物理核 core 5**（逻辑 CPU 5 和 21 是同一物理核的两个 SMT 兄弟线程，`thread_siblings_list = 5,21`），
报错为 AMD **Bank 5（UMC/数据链路）不可纠正错误**，触发 **data fabric sync flood**，平台被硬件直接强制复位。
崩溃时系统日志戛然而止，没有任何 `systemd-shutdown` / `Reached target reboot` 记录，pstore 为空，没有 watchdog 设备，
可以排除软件 `reboot`/`shutdown` 脚本、OOM、过热。

## 重启时间线（12-30 ～ 12-31）

`wtmp`、`sysstat sa31`（10 个 `LINUX-RESTART` 标记）与内核日志交叉核对：

| # | 启动（CST） | 下一次崩溃/重启前最后一条日志 | 下一次 boot 的 reset reason | 上一次崩溃导致的 MCE（Bank 5） |
|---|---|---|---|---|
| 1 | 12-30 11:14 前（正常启动） | 12-30 11:14:07 后日志中断 | —（12-31 00:50 那次启动日志里无 reset reason 行） | — |
| 2 | 12-31 00:49:21 | `syslog.2.gz` 12-30 11:14:07 起无更晚系统日志 | 无（kern.log.2.gz 无 reset reason 行） | 无记录 |
| 3 | 12-31 03:11:18 | 03:44:35 | `0x08000800` | CPU 21（APIC b），`baa0000000090150` |
| 4 | 12-31 03:45:05 | 05:30:08 | `0x08000800` | CPU 5（APIC a），`baa0000000090150` |
| 5 | 12-31 05:30:51 | 06:02:06 | `0x08000800` | CPU 21（APIC b），`baa0000000090150` |
| 6 | 12-31 06:03:21 | 06:44:27 | `0x08000800` | CPU 21（APIC b），`baa0000000040150` |
| 7 | 12-31 06:45:06 | 08:55:03 | `0x08000800` | CPU 21（APIC b），`baa0000000090150` |
| 8 | 12-31 08:56:16 | 16:48:21 | `0x08000800` | CPU 5（APIC a），`bea0000001000108`，ADDR `59a2c4` |
| 9 | 12-31 16:56:02 | 19:32:28 | `0x08000800` | CPU 5（APIC a），`baa0000000090150` |
| 10 | 12-31 19:34:20 | 21:29:45 | `0x08000800` | CPU 5（APIC a），`baa0000000090150` |
| 11 | 12-31 21:52:46（当前 boot） | 运行中 | `0x08000800` | CPU 5（APIC a），`bea0000000000108`，ADDR `5848b8` |

- 12-31 一天内 **9 次启动**（00:49、03:11、03:45、05:30、06:03、06:45、08:56、16:56、19:34、21:52 —— wtmp 记录 9 次 boot，sa31 记 10 次 LINUX-RESTART）。
- 12-15 之前只有零星重启（12-07 00:53/04:45、12-15 00:42），说明反复重启是 12-30 11:14 之后新出现的故障模式。
- 从 03:11 起的每次启动，内核都打印同一条签名：

```
x86/amd: Previous system reset reason [0x08000800]: an uncorrected error caused a data fabric sync flood event
mce: [Hardware Error]: CPU 5/21: Machine Check: 0 Bank 5: baa0000000090150
mce: [Hardware Error]: MISC d01a000000000000 SYND 4d000010 IPID 500b000000000
mce: [Hardware Error]: PROCESSOR 2:a20f10 SOCKET 0 APIC a/b microcode a20102e
```

## 根因判定依据

1. **`Previous system reset reason [0x08000800]`** 是 AMD 平台固件记录的"上一次复位原因"寄存器：data fabric sync flood（不可纠正错误导致的同步泛洪），属于硬件强制复位，不是 OS 发起的 reboot。
2. **每次 boot 恰好 1 条 MCE，均落在 MC5 Bank 5**（UMC 内存控制器/数据链路通道），且只出现在 CPU 5（APIC a）或 CPU 21（APIC b）——两者经 `topology/thread_siblings_list` 证实为同一物理核（core_id 5，APIC 10/11）。
3. **错误状态码**：`baa0000000090150` / `baa0000000040150` / `bea0000001000108` / `bea0000000000108`，bit 63 (VAL)=1、bit 61 (UC)=1（不可纠正）、bit 60 (EN)=1、bit 58 (PCC)=1；`ADDR` 出现在两个不同物理地址（`59a2c4`、`5848b8`），说明是核/链路级偶发不可纠正错误而非单点坏地址。
4. **日志边界**：每次崩溃时刻（上表"崩溃前最后一条日志"）之后没有任何关机流程记录（无 `systemd-shutdown`、无 `Reached target Shutdown/Reboot`、无 `reboot: Restarting`），说明不是软件触发。
5. **排除项**：
   - 无 OOM 导致整机重启的迹象（12-30 00:24 曾有一次 python3 OOM 但系统继续运行；内存 62G/swap 39G 充足）；
   - 传感器温度正常（Tctl 60~63°C，无过温降频/关机）；
   - cron / crontab / systemd timer / `/opt/scripts` / `/usr/local/bin` 均无 reboot/poweroff/shutdown/sysrq 调用；
   - `/dev/watchdog` 不存在，pstore 为空（无 panic/kdump 记录）。

## 次要历史线索

- 12-30 11:14:07 系统日志中断，之后 `sa30` 最后一个采样是 03:10 UTC（11:10 CST），`sa31` 首条是 12-30 16:50:47 UTC（12-31 00:50:47 CST）——期间约 13.5 小时无系统日志，直到 12-31 00:49 启动；这次启动的 `kern.log.2.gz` 中**没有** `Previous system reset reason` 行，无法确认复位原因（可能是手动断电/硬关机或固件未置位）。

## 处理方向

1. **软件侧即时缓解**：把故障物理核 core 5 的兄弟线程（cpu5、cpu21）通过 `/sys/devices/system/cpu/cpu{5,21}/online = 0` 隔离，避免该核继续执行触发不可纠正错误；开机自愈单元保证每次启动都执行。
2. **可观测**：安装 `rasdaemon`，持续记录 MCE 并提供重启后核对命令。
3. **软件栈升级**：内核 `7.0.0-44 → 7.0.0-56`、`linux-firmware`、`linux-base` 升级（含 AGESA/微码兼容修复）。
4. **固件/硬件**：BIOS 4204（2022-02）明显偏旧，需升级到 ASUS X570-PLUS 最新 BIOS（含新 AGESA，AMD 对 5950X MCE/sync flood 有多次修复）；若隔离 core 5 后仍出现新 MCE，则应走 CPU RMA/更换（该核已有不可纠正错误）。
