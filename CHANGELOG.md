# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- **Observability for "why did it break?"**: every CLI subcommand now writes a `cmd` event
  (`sub`, `exit_code`, `duration_ms`, `error`) and a panic hook writes `panic`
  (`message`, `location`, `thread`) into `<state>/events.log`; `vibe-anchor events` gained
  `--event`/`--grep`/`--since`/`--until` filters and `vibe-anchor events --summary [--json]`
  (per-event counts, `total`, `failed`), plus `[logging] events_log_mb` /
  `events_log_keep` rotation limits (default 10 MB × 3, `0` disables) with `flock`-serialized
  appends. One-shot diagnostics bundle: `vibe-anchor bug-report` (alias `diag`; `--json`
  top-level keys `version`/`platform`/`generated_at`/`events`/`update`/`config`/`doctor`;
  tokens and `[env]` values scrubbed, env tokens only reported as set/not-set + length).
- **Safe concurrent self-update**: `vibe-anchor update` now takes `<state>/update.lock`
  (O_EXCL, pid/token/time, stale after 600 s, holder-checked reclaim, Drop deletes only its
  own token), writes a unique temp file `<bin>.new.<pid>.<nanos>.<seq>` before renaming,
  renames the old binary to `<bin>.prev`, probes `--version` before keeping the new binary
  and skips idempotently when the target is already at the requested version. The same
  `FileLock` backs `_tick`'s `update-tick.lock`. Release pipeline guard:
  `tests/release_version_guard.sh` runs in `release.yml` before packaging and fails when the
  pushed tag differs from `Cargo.toml` version.

## [0.2.0] - 2026-12-30

Headline: every subcommand has a short alias, and the binary can update itself
from GitHub Releases (`vc up`). Ships the `update` command, the alias invariant
test, the update/rescue e2e suites in CI, and the website version bump.

### Added
- `vibe-anchor update` (alias `up`) checks GitHub Releases through
  `https://api.github.com/repos/<repo>/releases/latest` (`VIBE_ANCHOR_API_URL` can
  override it; `VIBE_ANCHOR_GITHUB_TOKEN` / `GH_TOKEN` is sent to the API only),
  downloads `vibe-anchor-<version>-<target-triple>.tar.gz` for the host platform
  (Linux x86_64/aarch64 gnu or musl, macOS x86_64/aarch64; `VIBE_ANCHOR_TARGET`
  overrides), verifies it against `SHA256SUMS`, backs up the old binary as
  `<bin>.prev`, swaps the new one in atomically (write `<bin>.new` + rename), then
  re-runs `install` to refresh symlinks/completion and rolls back if the new binary
  cannot even run. `--check` exits 0 when current, 2 when a newer release exists;
  `--version`, `--force`, `--dry-run` and `--json` are supported. HTTP goes through
  `curl` exactly like `install.sh`; `VIBE_ANCHOR_RELEASE_BASE_URL` and
  `VIBE_ANCHOR_BIN_PATH` point the downloads and the replaced file elsewhere.
- Every user-visible subcommand has a short alias (see README "Shorter forms"):
  `start`=`st`, `restart`=`re`, `anchor`=`an`, `run`=`ru`, `ensure`=`en`,
  `rename`=`mv`, `install`=`i`, `autostart`=`as`, `recover`=`rec`,
  `reconcile`=`rc`, `keep`=`kp`, `prune`=`pr`, `goal`=`go`, `doctor`=`doc`,
  `events`=`e`, `config`=`cfg`, `update`=`up`. A unit test walks
  `Cli::command()` and fails when a visible subcommand has no alias or when two
  share one; bash completion knows all of them (`vc st`, `vc ev --`, `vc 2` only
  completes session numbers instead of mixing in subcommands).
- `vibe-anchor switch <new-script>` (alias `sw`) is the one-command form of "switch
  this session's launch script": `vc switch cc-opendesign-004` swaps the current directory's
  session to 004, `--resume`s the same conversation and attaches; `vc switch <session>
  --launcher <B>` targets a specific session. A target that is not a session but names a launcher
  creates one in the current directory (same as `vc <script>`), and `--fresh` / `--resume-id` /
  `--arg` / `--env` / `--attach` / `--no-attach` / `--dry-run` work as on `restart`. It reuses
  `restart`'s in-place switching rather than a second code path. Bash completion covers the
  subcommand, the options, and both session and launcher candidates for the first argument;
  `tests/restart_e2e.sh` asserts the session-switch, current-directory, missing-launcher error,
  `--dry-run` no-op, unknown-target error and new-session paths.
- `vibe-anchor restart` now attaches right after the restart in an interactive terminal,
  so switching launchers is one command (`vc restart <session> --launcher cc-opendesign-004`)
  instead of `vck <session>` followed by `vc <script>`. `--attach` / `-a` forces the attach
  from scripts and pipes, `--no-attach` keeps a restart that never enters the session even on a
  TTY, and `--dry-run` prints the target launcher, the resumed session id and the attach decision
  without touching tmux or the registry. `--json` never attaches and reports `"attached"`.
  Bash completion covers the new flags; `tests/restart_e2e.sh` asserts the non-TTY default
  (stays background), the `--json`/`--attach` combination and the `--dry-run` no-op.
- Documentation-placement convention across the whole guidance surface (vibe-goal `git`-side counterpart): continuation/kickoff prompts, slash command, `help`, plan/implement phase requirements and the report/retro/review templates now state where deliverables go — process artifacts stay in `.vibe-anchor/goal/sessions/<session_id>/`, long-lived docs go to `docs/<category>/YYYY-MM-DD-<slug>.md` with a `docs/README.md` index line, and `docs/` root holds only the index. This repo now follows it: `docs/README.md` index added, `session-isolation.md` moved to `docs/audits/2026-12-29-session-isolation.md`.
- Session-isolation audit and multi-CLI support analysis (`docs/audits/2026-12-29-session-isolation.md`): the per-session goal chain is verified end to end (identity source, directory, lock, lookup, legacy claim, with the tests that cover each link), the same question is answered for Codex CLI, Gemini CLI, Qwen Code, OpenCode and Cursor CLI/Aider, and the conclusion is a per-protocol-family plan instead of one-by-one adapters. Codex CLI 0.153.4 was probed live: hooks share Claude's payload shape, `decision: "block"` continues the turn, `SessionStart` `additionalContext` reaches the model, and `codex resume` keeps the same session id.
- `vibe-anchor restart <target>` in-place launcher switching: `--launcher/-l <name|@alias|cmd|path>`
  relaunches the pane inside the same tmux session (dead panes are respawned via `respawn-pane`);
  for Claude-family launchers (`claude` / `cc-*`) it automatically continues the live conversation
  with `--resume <old Claude session-id>`, keeping the same conversation and its isolated
  `.vibe-anchor/goal/sessions/<session-id>/` goal tree. `--fresh` starts a new conversation,
  `--resume-id <sid>` resumes an explicit session id, `--arg <a>` forwards extra launcher args
  and `--env K=V` adds environment variables. Original launch args are preserved (stripped of the
  old launcher prefix, resume flags and `--va-fresh`), and the final resume target is reported in
  text and `--json` (`launcher_from`, `resumed_session_id`, `fresh`). tmux metadata and the
  registry stay in sync while preserving `@va_created` and session statistics. Bash completion
  covers the new flags and `--launcher`; `tests/restart_e2e.sh` runs in CI.
- `vibe-anchor` official open-source launch: MIT license, contribution guide,
  code of conduct, security policy, issue/PR templates, CI and release workflows.
- Remote install from GitHub Releases (`install.sh` downloads the prebuilt
  binary when no local `Cargo.toml` is present, verifies `SHA256SUMS`).
- Copy-paste installation prompt for Claude Code in `README.md` / `README.zh-CN.md`.

### Changed

- **`vcs` is now the shortcut for `switch` instead of `send`.** `vcs <script>` swaps the
  current directory's session to that launcher in place (session-first, launcher-second:
  `vcs <session>` needs `--launcher <script>`, `vcs <unknown>` fails like `vc switch`),
  resumes the same conversation and attaches — the one-command form of "start the session
  with another `cc-*` script and keep the dialogue". The old `send` behavior is still
  available as `vc s` / `vibe-anchor send` (and the full `send` subcommand is unchanged);
  only the `vcs` argv0 mapping, the completion entry and the docs moved. Bash completion
  offers both session and launcher candidates for `vcs`, and `tests/restart_e2e.sh`
  exercises the real argv0 path (switch in place, missing-launcher error, unknown target,
  and that `vcs` and `vc switch` produce identical output).
- Split the goal engine into the standalone [`vibe-goal`](https://github.com/vibe-coding-labs/vibe-goal)
  repository/binary (private during the split test). `vibe-anchor` no longer
  embeds the engine: `vibe-anchor goal …` delegates all arguments and the exit
  code to `vibe-goal` (found at `~/.local/bin/vibe-goal`, then `PATH`);
  `start --no-attach` calls `vibe-goal kickoff`, `attach` calls
  `vibe-goal human-attach`, and the tmux `client-detached` hook calls
  `vibe-goal human-detach`.
- `vibe-goal install` now owns the `/vibe-goal` slash command, Stop/SessionStart
  hooks and the `vibe-goal-watchdog.timer` systemd unit (goal state in
  `.vibe-anchor/goal/` and the registry/events stay shared with `vibe-anchor`).

### Removed

- Built-in `src/goal.rs` engine from the `vibe-anchor` binary (moved to `vibe-goal`).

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

[Unreleased]: https://github.com/vibe-coding-labs/vibe-anchor/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/vibe-coding-labs/vibe-anchor/releases/tag/v0.2.0
[0.1.0]: https://github.com/vibe-coding-labs/vibe-anchor/releases/tag/v0.1.0
