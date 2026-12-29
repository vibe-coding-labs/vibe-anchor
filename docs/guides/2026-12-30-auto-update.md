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

## 流程

1. **查最新版本**：`GET https://api.github.com/repos/vibe-coding-labs/vibe-anchor/releases/latest`
   取 `tag_name`（`VIBE_ANCHOR_API_URL` 可替换整个 API 地址）。若 `VIBE_ANCHOR_GITHUB_TOKEN`
   / `GH_TOKEN` / `GITHUB_TOKEN` 存在，仅随该请求发送 `Authorization`，不发给下载域名。
2. **选资产**：`vibe-anchor-<version>-<target-triple>.tar.gz`。三元组由
   `uname -s/-m` 映射（Linux x86_64/aarch64 默认 gnu，`VIBE_ANCHOR_TARGET_LIBC=musl`
   时为 musl；macOS x86_64/aarch64 → apple-darwin）；`VIBE_ANCHOR_TARGET` 可整段覆盖。
3. **下载并校验**：下载归档与同目录 `SHA256SUMS`，用 `sha256sum`/`shasum -a 256`
   比对；不一致立即中止，旧二进制不动。
4. **原子替换**：从 tar 里解出 `vibe-anchor`，旧文件改名为 `<bin>.prev`，新文件先写到
   `<bin>.new` 再 `rename` 覆盖目标路径（同目录保证 rename 原子性）。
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
| `VIBE_ANCHOR_TARGET` / `VIBE_ANCHOR_TARGET_LIBC` | 目标三元组 / musl 选择 |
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
- **CI**：`.github/workflows/ci.yml` 在 Linux 上跑 `tests/update_e2e.sh` 与
  `tests/rescue_e2e.sh`。

## 边界与已知限制

- 只支持 Linux（gnu/musl）与 macOS（x86_64/arm64）；其它平台需源码构建。
- 需要系统里有 `curl`，以及 `sha256sum` 或 `shasum`。
- 无网络时直接报错退出（不重试引导）；离线机器请用 `install.sh` + 本地介质安装。
- 替换目标目录需可写；没有写权限时报 `/bin/vibe-anchor` 之类路径的错误，建议用
  `VIBE_ANCHOR_BIN_PATH` 指向用户目录。
- 更新不会改动 `vibe-goal`（独立仓库），它有自己的安装脚本。
