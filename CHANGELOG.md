# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `vibe-anchor` official open-source launch: MIT license, contribution guide,
  code of conduct, security policy, issue/PR templates, CI and release workflows.
- Remote install from GitHub Releases (`install.sh` downloads the prebuilt
  binary when no local `Cargo.toml` is present, verifies `SHA256SUMS`).
- Copy-paste installation prompt for Claude Code in `README.md` / `README.zh-CN.md`.

### Planned

- Extract the built-in goal engine into a separate `vibe-goal` repository and
  binary (see the roadmap in `README.md`).

## [0.1.0] - 2026-12-28

### Added

- Dedicated tmux server (`tmux -L va`) anchoring for Claude Code, Codex,
  OpenCode, Gemini and custom AI CLI sessions; attach/detach/prompt/capture
  from any SSH client.
- Per-directory multi-session registry with `va-<slug>-<n>` naming, short
  targets, tab completion and a TUI with row/tree views.
- `auto`/`hold` state machine, `ensure` systemd user timer, prune limits,
  event log and PNG screenshots.
- Built-in goal mode (`/vibe-goal`): plan, task phases/m methodologies,
  turns/tokens/minutes budgets, evidence per acceptance criterion, validate
  gates, Stop hook auto-continuation and watchdog auto-recovery.
- Bilingual README (English default + 简体中文) and the
  [project website](https://vibe-coding-labs.github.io/vibe-anchor/).

[Unreleased]: https://github.com/vibe-coding-labs/vibe-anchor/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/vibe-coding-labs/vibe-anchor/releases/tag/v0.1.0
