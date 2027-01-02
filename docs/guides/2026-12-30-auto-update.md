# 自动更新机制：`vibe-anchor update`

> 2026-12-30 · 适用版本 v0.2.0+

## 结论

`vibe-anchor update`（缩写 `va up`）直接从 GitHub Releases 检查并替换本机安装的
`vibe-anchor` 二进制。它沿用 `install.sh` 的同一套下载/校验规则，不引入 TLS/HTTP
依赖（通过 `curl` 子进程），在替换前后都做了自检与回滚。

日常用法：

```bash
va update --check   # 已是最新：退出 0；有新版本：退出 2
va update           # 下载 → SHA256SUMS 校验 → 原子替换 → 自动 `install`
va up --version v0.2.0 --force   # 指定版本 / 强制重装
va up --dry-run --json           # 只看计划，机器可读
```

## 自动更新（默认开启）

`vibe-anchor` 自己会定时检查 GitHub Releases 并自更新，**默认开启**。

```toml
# ~/.config/vibe-anchor/config.toml
[update]
enabled = true        # 总开关（默认 true）
interval_hours = 24   # 两次检查的最小间隔（默认 24；0 = 不做定时检查）
auto_install = true   # 发现新版本直接安装（默认 true；false = 只提示，跑 `vc up`）
```

实现要点：

- **不在命令路径上等网络**：每次 CLI 启动先读 `<state>/update-check.json`，只有「到期」且
  没有正在跑的 tick 时才派生后台 `vc _tick`（stdin/stdout/stderr 全部丢弃、带
  `VIBE_ANCHOR_INTERNAL=1` 防递归）；未到期 / 开关关闭零 IO。判断「有没有 tick 在跑」看
  `<state>/update-tick.lock` 是否被**未过期**持有者占用（`tick_running`）：崩溃残留的过期锁
  不阻断派生，否则自动升级会一直早退卡住。
- **统一入口 `_tick`**：CLI 后台进程与 systemd `vibe-anchor-update.timer` 都调它。它先抢
  `<state>/update-tick.lock`（O_EXCL，内容含 pid/token/时间，10 分钟过期且回收前校验持有者，
  Drop 只删自己 token 的锁），抢到锁后**再判一次**是否到期，避免并发请求；检查结果写 `update-check.json`（先写 `.tmp` 再 rename，读到半截 JSON 视为
  「从未检查」）。
- **失败不破坏**：网络/API 失败只落一条带 `error` 的状态与 `auto-update-check` 事件，**同样
  按间隔节流**（网络故障时不会每分钟重试）；从不动二进制，`_tick` 永远退出 0，不会让 timer
  单元变成 failed。
- **自动安装复用 update 流程**：发现新版本且 `auto_install=true` 时调用
  `update::run(version=<最新 tag>, force=true)`，即 SHA256SUMS 校验、`.prev` 备份、
  `--version` 自检失败回滚，全部沿用 `update` 子命令。
- **systemd**：`vibe-anchor install --systemd` 在自动更新开启时写
  `vibe-anchor-update.service`（`ExecStart=<当前可选执行文件> _tick`）与
  `vibe-anchor-update.timer`（`OnUnitActiveSec=interval_hours*3600s`）并
  `enable --now`；关闭开关则不写、并删除旧单元、`disable --now`。
- **可观测**：`vc config` 输出含 `[update]` 段（`enabled`/`interval_hours`/`auto_install` 与上次
  检查时间）；`vc doctor` 显示 `auto-update` 行（开关、间隔、上次结果或失败原因）。

环境变量（优先级高于配置文件）：

| 变量 | 作用 |
|------|------|
| `VIBE_ANCHOR_AUTO_UPDATE=0\|off\|false\|no\|disable` | 临时关闭自动更新 |
| `VIBE_ANCHOR_AUTO_UPDATE=1\|on\|true\|yes\|force` | 强制开启（即使配置写了 false） |
| `VIBE_ANCHOR_UPDATE_INTERVAL_HOURS=N` | 覆盖检查间隔（小时） |

手动验证（不污染真实安装）：

```bash
# 只看检查结果，输出 checked/current/latest/update_available
VIBE_ANCHOR_STATE_DIR=/tmp/va-state va _tick --json
# 关闭开关：零请求、不写状态文件
VIBE_ANCHOR_AUTO_UPDATE=0 VIBE_ANCHOR_STATE_DIR=/tmp/va-state va _tick --json
# 真实 GitHub 只读检查（不下载不替换）
va update --check --json
```

## 发版流程（与自动升级一致性）

客户端自动升级只看 GitHub Release 的 tag 与下载地址，因此发版顺序必须保证
「Cargo.toml 版本 == tag == 归档内二进制版本」：

1. 改 `Cargo.toml` 的 `[package] version`（如 `0.2.0` → `0.3.0`），同步更新
   `CHANGELOG.md` 与需要体现版本的文档；
2. 提交并推送 `main`（`git switch main && git push origin main`），给发布提交打 tag：
   `git tag v0.3.0 && git push origin v0.3.0`；
3. GitHub Actions `Release` 工作流在**打包前**先执行
   `bash tests/release_version_guard.sh "$GITHUB_REF_NAME"`：`tag` 去掉 `v` 前缀必须等于
   `Cargo.toml` 的 `package.version`，不一致直接失败，不会产出版本号与二进制对不上的
   release（本地可随时跑 `bash tests/release_version_guard.sh v0.3.0` 预检）；
4. 工作流按 `release.yml` 的 4 个 target 矩阵（`x86_64-unknown-linux-gnu`、
   `aarch64-unknown-linux-gnu`、`x86_64-apple-darwin`、`aarch64-apple-darwin`）构建，
   产物命名 `vibe-anchor-<version>-<target>.tar.gz`，汇总 `SHA256SUMS` 后发布 GitHub Release；
   矩阵与客户端选资产规则有单测 `release_matrix_targets_align_with_update_asset_names` 守卫；
5. 客户端（v0.2.0+，默认 `[update] enabled=true`）在下次到期时由后台 `_tick` 查
   `releases/latest` 拿到新 tag，自动下载当前平台归档、校验 `SHA256SUMS`、拿
   `<state>/update.lock` 互斥锁后原子替换（唯一临时文件 + `.prev` 备份 + `--version` 自检回滚），
   随后跑新版 `install` 刷新软链/补全/systemd 单元；
6. 验证：`va bug-report`（或 `va diag`）看版本与 `update-check` 状态，`va events --summary`
   看 `update.install` / `update.failed` 计数；本地演练见 `tests/update_e2e.sh`、
   `tests/auto_update_e2e.sh`、`tests/update_concurrency_e2e.sh`（127.0.0.1 假 release，不碰真实安装）。

## 流程

1. **查最新版本**：`GET https://api.github.com/repos/vibe-coding-labs/vibe-anchor/releases/latest`
   取 `tag_name`（`VIBE_ANCHOR_API_URL` 可替换整个 API 地址）。若 `VIBE_ANCHOR_GITHUB_TOKEN`
   / `GH_TOKEN` / `GITHUB_TOKEN` 存在，仅随该请求发送 `Authorization`，不发给下载域名。
   匿名 API 每 IP 每小时只有 60 次额度，回 **403** 时限流兜底生效：改走
   `https://github.com/<repo>/releases/latest` 的 302 重定向解析 tag（`VIBE_ANCHOR_LATEST_REDIRECT_URL`
   可替换），网页入口没有 API 额度；此时 assets 列表为空，下载前由 HEAD 存在性校验兜底。
   403 以外（404、超时、DNS 失败）照常报错并计入失败节流。
2. **选资产**：`vibe-anchor-<version>-<target-triple>.tar.gz`。三元组由
   `uname -s/-m` 映射（Linux x86_64/aarch64 默认 gnu，`VIBE_ANCHOR_TARGET_LIBC=musl`
   时为 musl；macOS x86_64/aarch64 → apple-darwin）；`VIBE_ANCHOR_TARGET` 可整段覆盖。
3. **下载并校验**：下载归档与同目录 `SHA256SUMS`，用 `sha256sum`/`shasum -a 256`
   比对；不一致立即中止，旧二进制不动。
4. **加锁与原子替换**：下载/校验/替换全程持有 `<state>/update.lock`（O_EXCL 创建，内容记录
   `pid`/`token`/`time`，超过 600 秒的过期锁校验持有者后回收，Drop 只删自己 token 的锁）；
   并发 update 时后来者直接提示「另一个更新正在进行」且不碰目标二进制。从 tar 里解出
   `vibe-anchor`，旧文件 `rename` 为 `<bin>.prev`，新文件先写到唯一临时文件
   `<bin>.new.<pid>.<纳秒>.<序号>` 再 `rename` 覆盖目标路径（同目录保证 rename 原子性），
   失败会清理自己的临时文件。
5. **自检与回滚**：以新二进制运行 `--version`，输出须含 `vibe-anchor`；失败则从
   `.prev` 拷回并报错退出。
6. **收尾**：成功后调用新版自己的 `install`，刷新 `~/.local/bin` 软链、bash 补全与
   shell hook。

`--check` 不发下载请求、不替换；`--json` 可与全局 `--json` 任一位置使用。

## 覆盖项（测试 / 内网镜像 / 自定义安装）

| 变量 | 作用 |
|------|------|
| `VIBE_ANCHOR_REPO` | 仓库 `owner/name`（默认 `vibe-coding-labs/vibe-anchor`） |
| `VIBE_ANCHOR_API_URL` | 最新版本 API 地址（默认 GitHub 官方 API） |
| `VIBE_ANCHOR_RELEASE_BASE_URL`（别名 `VIBE_ANCHOR_BASE_URL`） | 下载基址，拼上 `/<tag>/<asset>` |
| `VIBE_ANCHOR_BIN_PATH` / `--bin` | 要替换的二进制路径（默认当前可执行文件、其次 `~/.local/bin/vibe-anchor`） |
| `VIBE_ANCHOR_TARGET` / `VIBE_ANCHOR_TARGET_LIBC` | 目标三元组 / musl 选择（协议说明：`release.yml` 默认只构建 gnu 与 macOS 4 个 target，`musl` 变体不在默认矩阵内，仅在 `VIBE_ANCHOR_TARGET_LIBC=musl` 显式选择且对应 tag 存在 musl 归档时可用；单测 `release_matrix_targets_align_with_update_asset_names` 与 `platform_mapping_covers_gnu_musl_and_macos` 覆盖） |
| `VIBE_ANCHOR_CURL` | 指定 curl 可执行文件 |
| `VIBE_ANCHOR_GITHUB_TOKEN`、`GH_TOKEN`、`GITHUB_TOKEN` | 仅用于 API 请求的鉴权（提高限速） |

## 测试

- **单元测试**（`cargo test`）：平台映射、URL/资产命名与基址覆盖、版本比较与
  `vX.Y.Z` 归一化、GitHub latest JSON 解析、`SHA256SUMS` 两种格式、真实 sha256 向量、
  假 curl 注入坏校验和时不替换（旧内容保持、无 `.new`/`.prev`）、token 只加给 API、重定向
  解析 tag。
- **端到端** `tests/update_e2e.sh`：用 `python3 -m http.server` 只绑 `127.0.0.1` 模拟
  releases 目录，构造 v0.0.1 / v9.9.9 / v8.8.8（坏校验和）三个假 release 与假二进制
  （`--version`/`install` 打印标记）。断言：`--check` 有新版本退出 2、最新退出 0；真实
  下载+替换后 `--version` 变为 9.9.9 且 `.prev` 保留旧版本、假 `install` 被调用；坏校验和
  中止且二进制仍是 9.9.9；API 不可达与资产 404 报错且二进制不变；`VIBE_ANCHOR_BASE_URL`
  别名生效、`--dry-run` URL 正确。
- **自动更新 e2e** `tests/auto_update_e2e.sh`：本地 `127.0.0.1` 假 release + 记录每个 GET
  的静态服务，直接驱动 `_tick`。断言：首次 tick 请求 API 并自动安装到 9.9.9（`.prev` 为原
  0.2.0、状态 `checked:true` 且 `latest:"9.9.9"`）；崩溃残留的过期 `update-tick.lock` 被回收后，
  普通命令启动派生的后台 tick 仍能自动升级到 9.9.9；紧接着再 tick 0 请求、`checked:false`；
  `VIBE_ANCHOR_AUTO_UPDATE=0` 0 请求且不写状态、二进制不变；API 不可达时退出 0、状态带
  `error`、二进制不变、且失败同样节流；`auto_install=false` 只提示不替换。
- **真实链路**：`va update --check --json` 实测 `current/latest` 与退出码（已最新 0、有新版本 2）。
- **并发 e2e** `tests/update_concurrency_e2e.sh`：同一目标二进制同时起 6 个 `update` 进程
  （本地服务延迟归档响应拉宽持锁窗口），断言最终 `--version` 为新版本且可运行、`update.install`
  成功事件恰好 1 条、状态目录无 `update.lock` 残留；另验证新鲜锁被占用时提示「另一个更新正在进行」
  且目标不变、过期锁被回收后正常升级。
- **版本守卫**：`tests/release_version_guard.sh` 校验 tag 与 `Cargo.toml` 版本一致（`release.yml`
  打包前调用，CI 也会跑）。
- **CI**：`.github/workflows/ci.yml` 在 Linux 上跑 `tests/update_e2e.sh`、
  `tests/auto_update_e2e.sh`、`tests/rescue_e2e.sh` 等。

## 边界与已知限制

- 只支持 Linux（gnu/musl）与 macOS（x86_64/arm64）；其它平台需源码构建。
- 需要系统里有 `curl`，以及 `sha256sum` 或 `shasum`。
- 无网络时直接报错退出（不重试引导）；离线机器请用 `install.sh` + 本地介质安装。
- 替换目标目录需可写；没有写权限时报 `/bin/vibe-anchor` 之类路径的错误，建议用
  `VIBE_ANCHOR_BIN_PATH` 指向用户目录。
- 更新不会改动 `vibe-goal`（独立仓库），它有自己的安装脚本。
