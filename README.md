# vibe-anchor

把 Claude Code 会话锚在远端机器的 tmux 里——SSH 断了，会话照常 7×24 跑；随时列出、接管、交还。

Rust 编写的 CLI 工具。

## 规划中的能力

- `list`：列出所有被托管的 Claude Code 会话（tmux session / window、状态、最后活动时间、是否在等待输入）
- `attach`：从任意终端接入某个会话，与 Claude Code 交互
- `takeover` / `detach`：人类接管正在跑的会话，或把控制权交还给无人值守模式
- 会话与你的 SSH 连接解耦：断开重连、换机器、换终端都能找回同一个现场

## 状态

仓库刚创建，等待规划与实现。

## 命名

`vibe-anchor` —— 锚。会话锚在机器上，不随 SSH 会话消失。
