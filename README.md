# vibe-anchor

[![License: MIT](https://img.shields.io/github/license/vibe-coding-labs/vibe-anchor.svg)](LICENSE)
[![CI](https://github.com/vibe-coding-labs/vibe-anchor/actions/workflows/ci.yml/badge.svg)](https://github.com/vibe-coding-labs/vibe-anchor/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/vibe-coding-labs/vibe-anchor)](https://github.com/vibe-coding-labs/vibe-anchor/releases/latest)
[![Rust](https://img.shields.io/badge/rust-1.96%2B-orange)](https://www.rust-lang.org/)

**Anchor your AI coding sessions in tmux — survive SSH disconnects, run 24/7, take over and hand back anytime.**

[English](README.md) | [简体中文](README.zh-CN.md)

## One-prompt install (copy this into Claude Code)

```text
Install vibe-anchor and vibe-goal on this machine for me.
1. Run the vibe-anchor release installer: curl -fsSL https://github.com/vibe-coding-labs/vibe-anchor/releases/latest/download/install.sh | bash
   (set VIBE_ANCHOR_VERSION=v0.2.0 to pin a version; it runs `vibe-anchor install --systemd` and verifies SHA256SUMS).
2. Install the standalone goal engine `vibe-goal`:
   git clone https://github.com/vibe-coding-labs/vibe-goal.git && cd vibe-goal && ./install.sh
   (during the split test the repo is private, so use SSH/`gh` auth or an existing local checkout; it installs ~/.local/bin/vibe-goal and runs `vibe-goal install` to add the /vibe-goal slash command plus Stop/SessionStart hooks, idempotent).
3. Confirm `vibe-anchor --version`, `vibe-goal --version`, `vibe-anchor doctor` and `vibe-anchor goal status` succeed, then report the output.
```

Copy the whole block above, paste it into Claude Code, and it installs, verifies and reports a health check. Manual installs and self-update (`vc up`) are documented under [Install](#install).

---

## What it does

`vibe-anchor` hosts every CLI coding-agent session (Claude Code, Codex, OpenCode, Gemini, …) inside its own **dedicated tmux server** (`tmux -L va`), so it never touches the dozens of sessions on your default server. Your terminal is just a client you can attach to and detach from whenever you like.

- **Your session is keyed by the directory's absolute path** — a directory can host multiple sessions (`vc new` each time); names look like `va-<short-slug>-<n>` (e.g. `va-vibe-anchor-1`).
- **Launchers are plain commands on your PATH** — built-in AI CLIs (`claude`, `codex`, `opencode`, `gemini`, `qwen`, `aider`, `cursor-agent`, `amp`, `droid`, `goose`, `crush`, `kimi`, `cline`) and `cc-*` wrappers. Whatever you run in a terminal works here too.
- **Resume flags are adapted per tool** — `claude`/`cc-*` → `--continue`; `codex` → `resume --last`; `opencode` → `--continue`; `gemini` → `--resume`; unknown CLIs don't get one (`--fresh` forces a new session).
- **Any CLI or custom script works** — pass `vc new ./my-agent.sh` or declare a `[launchers]` alias.
- **State machine** — `auto` (unattended) and `hold` (human takeover). Attaching switches to `hold`; detaching restores the previous mode.
- **Per-session isolation, also across CLIs** — goal state lives under `.vibe-anchor/goal/sessions/<session_id>/`, one tree per conversation, so two sessions in the same directory never read, write or drive each other's goal. Everything a launcher gets from vibe-anchor (`VIBE_ANCHOR_SESSION` / `VIBE_ANCHOR_DIR`) is exported for every tool, so tmux/directory isolation applies to Codex, OpenCode, Gemini and the rest too; session-id-level hook isolation is layered by protocol family (Codex and Qwen share Claude's Stop/SessionStart protocol, Gemini needs a translated AfterAgent, OpenCode needs a plugin shim). See [docs/audits/2026-12-29-session-isolation.md](docs/audits/2026-12-29-session-isolation.md) for the audited chain and the comparison table against Claude Code, Codex CLI, Gemini CLI, Qwen Code, OpenCode, Cursor CLI and Aider.
- **Goal loop (`/vibe-goal`, powered by the standalone `vibe-goal` engine)** — decompose a goal into tasks, enforce budgets (turns / tokens / minutes), require evidence per acceptance criterion, auto-continue with a Stop hook, and gate delivery by methodology phases and validation runs. The engine was split into a separate repository ([`vibe-coding-labs/vibe-goal`](https://github.com/vibe-coding-labs/vibe-goal)); `vibe-anchor goal …` delegates to the `vibe-goal` binary.

## Website & why it exists

- **Website**: <https://vibe-coding-labs.github.io/vibe-anchor/> (source in `website/`, TypeScript + React + Ant Design + Vite + Three.js 3D demos). Local dev: `cd website && npm install && npm run dev`, or `npm run build` and let `.github/workflows/deploy-website.yml` deploy to GitHub Pages.
- **Why**: AI coding CLIs are powerful, but being stuck inside a terminal hurts — an SSH disconnect kills the turn, you can't close the laptop, dozens of directory sessions are hard to track, 503 retries flood the chat, long tasks blow up context, and "done" often has no verifiable evidence. vibe-anchor wraps sessions in a dedicated tmux server + state machine + watchdog + a built-in goal loop to cover each of those.
- **What else it gives you**: parallel multi-session overview, unattended loops (goal + watchdog + systemd timer), methodology-driven quality gates (TDD / debug / refactor / review templates), traceable deliverables (`report.md` / `audit.json` / `retro.md` / `handoff.md`), and one entry point for many AI tools.

## Install

The one-line path for Claude is the copy-paste block at the very top of this README; it downloads the verified release, runs `vibe-anchor install`, and installs the standalone `vibe-goal` engine (which wires the `/vibe-goal` slash command and hooks).

### From a release (prebuilt binary)

```bash
# latest release (Linux x86_64/aarch64, macOS x86_64/arm64)
curl -fsSL https://github.com/vibe-coding-labs/vibe-anchor/releases/latest/download/install.sh | bash

# pin a version and/or customize the install directory
VIBE_ANCHOR_VERSION=v0.2.0 VIBE_ANCHOR_INSTALL_DIR=~/.local/bin \
  bash -c "$(curl -fsSL https://github.com/vibe-coding-labs/vibe-anchor/releases/latest/download/install.sh)"
```

The release installer verifies the archive against the release `SHA256SUMS` before installing `~/.local/bin/vibe-anchor`.

### Update

```bash
vibe-anchor update --check   # exits 0 when current, 2 when a newer release exists
vibe-anchor update           # download → verify SHA256SUMS → swap the binary → re-run `install`
vc up                        # same thing, short alias
```

`update` reads `https://api.github.com/repos/vibe-coding-labs/vibe-anchor/releases/latest`,
picks `vibe-anchor-<version>-<target-triple>.tar.gz` for your platform (Linux x86_64/aarch64
gnu or musl, macOS x86_64/arm64), checks it against `SHA256SUMS`, keeps the old binary as
`vibe-anchor.prev`, and rolls back if the new one cannot run. Concurrent `update` processes
are serialized by `<state>/update.lock` (O_EXCL, pid/token/time, stale after 600s); the loser
prints "另一个更新正在进行" and never touches the binary. `--version v0.2.0` installs a
specific release, `--force` reinstalls the latest, `--dry-run` only prints the plan,
`--json` prints machine-readable output. It goes through `curl`, same as `install.sh`;
`VIBE_ANCHOR_REPO`, `VIBE_ANCHOR_API_URL`, `VIBE_ANCHOR_RELEASE_BASE_URL`,
`VIBE_ANCHOR_BIN_PATH` and `VIBE_ANCHOR_GITHUB_TOKEN` override the defaults.

### Auto-update (on by default)

vibe-anchor checks GitHub Releases in the background and updates itself. It is **on by
default**; leave it alone unless you want it off.

```toml
# ~/.config/vibe-anchor/config.toml
[update]
enabled = true        # master switch
interval_hours = 24   # minimum hours between checks (0 = no scheduled checks)
auto_install = true   # false = only report the new version, run `vc up` yourself
```

- The CLI never blocks on the network: when a check is due, it spawns a detached `vc _tick`
  that throttles itself through `<state>/update-check.json` (one request per
  `interval_hours`, failures are logged but never fail your command).
- `vibe-anchor install --systemd` also installs `vibe-anchor-update.timer`, whose period is
  `interval_hours`; turning `enabled` off removes those units and stops the timer.
- Turn it off at any time with `[update] enabled = false` or for one shell with
  `VIBE_ANCHOR_AUTO_UPDATE=0` (also `1/on/true/yes/force` to force it back on);
  `VIBE_ANCHOR_UPDATE_INTERVAL_HOURS=N` overrides the interval.
- Installs reuse the `update` flow: SHA256SUMS verification, `vibe-anchor.prev` backup and
  rollback if the new binary cannot run. `vc config` and `vc doctor` show the switch,
  the interval and the last check result.
- Anonymous GitHub API allows 60 requests per IP per hour; when it replies 403 (rate
  limited) the check falls back to the `releases/latest` redirect on github.com (no API
  quota), so auto-update keeps working. Set `VIBE_ANCHOR_GITHUB_TOKEN` to use the API
  with your own quota.

### From source

```bash
git clone https://github.com/vibe-coding-labs/vibe-anchor.git
cd vibe-anchor
./install.sh
# = cargo build --release
#   + symlink ~/.local/bin/{va,vc,vibe-anchor,vibe-claude,vcl,vck,vca,vcn,vcr,vcd,vcs,vcg,vcp,vcc,vce} -> target/release/vibe-anchor
#   + write ~/.local/bin/vibe-anchor-shell.sh and source it from ~/.bashrc
#   + install and enable ~/.config/systemd/user/vibe-anchor-ensure.timer
#   + run va doctor
```

`install.sh` auto-detects the mode (`VIBE_ANCHOR_MODE=auto|source|release`): inside a source tree it builds with Cargo, otherwise it downloads a verified release binary.

Requirements: Rust toolchain (source mode only), system `tmux`, and `python3` + Pillow (only for PNG screenshots). Everything else is in the single static-friendly binary.

## Open source

vibe-anchor is an open-source project released under the [MIT License](LICENSE).
Issues, discussions and pull requests are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md),
the [Code of Conduct](CODE_OF_CONDUCT.md), and [SECURITY.md](SECURITY.md) for
reporting vulnerabilities privately. User-visible changes are tracked in
[CHANGELOG.md](CHANGELOG.md). Long-lived docs (plans, audits, design notes, runbooks)
are indexed in [docs/README.md](docs/README.md).

## Everyday usage

```bash
# 1) List sessions bound to the current directory (default: current dir; --all for everything, --all-tmux includes non-managed sessions)
vibe-anchor list
vibe-anchor list --dir ~/github/foo
vibe-anchor list --all

# 2) Start a new session in the current directory with a launcher
vibe-claude new cc-opencode
vibe-claude new cc-opencode-001 --dir ~/github/foo
vibe-anchor new cc-agent --fresh      # no --continue
vibe-anchor new                      # default launcher (claude)
vibe-claude new cc-opencode --no-attach   # background only

# 3) Attach (target: session name / short index / Claude session-id prefix / absolute path / unique substring; omit = current dir)
vibe-anchor attach
vibe-anchor attach va-foo-1a2b3c4d
vibe-anchor attach ~/github/foo

# 4) Bare target shorthand — a first arg that isn't a subcommand means attach
vc va-vibe-anchor-2                  # same as vc a va-vibe-anchor-2
vc vibe-anchor-2                     # same as vc va-vibe-anchor-2 (va- prefix optional)
vc 2                                 # short index: the unique va-<slug>-2 (lists candidates if ambiguous)
vc c4a49402                          # Claude session-id prefix (case-insensitive, unique match)
vc /home/u/github/foo                # directory (same as vc a ~/github/foo)
vc cc-agent-001                      # no session match → treated as launcher script, starts a new session here
                                     # precedence: session (name/index/session-id/dir/substring) > launcher script
vc va-vibe-anchor-2 --dry-run        # options still work (--no-hold / --release-on-exit / --json …)
```

### Supported AI tools

vibe-anchor is essentially "anchor any terminal TUI in tmux + multi-session management + auto-resume + state detection", so it is not tied to Claude Code:

| Tool | Start | Resume flag | State detection |
|---|---|---|---|
| Claude Code (`claude` / `cc-*` wrappers) | `vc new claude` | `--continue` | Full (working/idle/waiting/retrying, `/goal active`) |
| Codex (`codex`) | `vc new codex` or `vc codex` | `codex resume --last` | TUI (idle/working/waiting) |
| OpenCode (`opencode`) | `vc new opencode` | `--continue` | idle/working |
| Gemini CLI (`gemini`) | `vc new gemini` | `--resume` | generic idle/working |
| Other AI CLIs (qwen / aider / cursor-agent / amp / droid / goose / crush / kimi / cline…) | `vc new <name>` | none by default (`--arg` to add) | generic |
| Custom scripts / wrappers (`./agent.sh`, `cc-*`) | `vc new ./agent.sh`, `vc cc-agent-001` | user-controlled | generic |

- `vibe-anchor doctor` lists whether built-in AI CLIs are on your PATH; `vc <TAB>` completes both sessions and launchers.
- Adding a tool only needs it on PATH (or a path/alias); `vc new <launcher>` anchors it. For custom gateways/models, use a `cc-*` wrapper script.

### Shorter forms

Every user-visible subcommand has a short alias — type it exactly like the full name:

```bash
cd ~/github/foo
vibe-claude            # exactly 1 session here → attach directly; otherwise open the TUI
vc vibe-anchor-2       # attach directly (also vc 2 / vc <session-id prefix> / vc <dir>)
vibe-claude a / ls     # subcommand aliases: a=attach ls=list n=new r=release d=detach p=prompt c=capture
vcl                    # = vibe-claude list (shortcut symlinks installed by install)
vck va-a-1 va-b-2      # = vibe-claude kill (multiple targets at once)
vck '*'                # wildcard: kill all sessions in the current dir (va-*, va-vibe-anchor-*, [12]; add --all for global)
vca / vcn / vcr / vcd  # = attach / new / release / detach
vcs <script>           # = switch: swap the current directory's session to <script> in place (vs send: `vc s` / `vibe-anchor send`)
vcp / vcc / vcg        # = prompt / capture / global
vce                    # = events (observability event log)
vibe-claude reconcile  # re-claim sessions after a directory rename, report stray/orphan sessions
```

Full alias table (prefix-matching also works: `vc sta<TAB>` completes `start`):

| Command | Alias | Command | Alias | Command | Alias |
|---|---|---|---|---|---|
| `list` | `ls` `l` | `global` | `g` | `start` | `st` |
| `new` | `n` | `attach` | `a` | `anchor` | `an` |
| `release` | `r` | `detach` | `d` | `send` | `s` |
| `capture` | `c` | `switch` | `sw` | `kill` | `k` |
| `prompt` | `p` | `run` | `ru` | `restart` | `re` |
| `ensure` | `en` | `rename` | `mv` | `install` | `i` |
| `autostart` | `as` | `recover` | `rec` | `reconcile` | `rc` |
| `keep` | `kp` | `prune` | `pr` | `goal` | `go` |
| `doctor` | `doc` | `events` | `e` | `config` | `cfg` |
| `update` | `up` | `bug-report` | `diag` | | |

### Switching the launch script in place?

One command instead of `vck` then `vc`: swap the session to another launcher, `--resume` the same conversation and attach.

```bash
vcs cc-opendesign-004                    # = vc switch cc-opendesign-004 (current directory's session)
vcs va-markdown-ren-1 --launcher cc-opendesign-004   # = vc switch <session> --launcher <script>
vcs cc-opendesign-004 --dry-run          # show the target launcher / resumed session without changing anything
```

The first positional argument is resolved session-first, launcher-second: a session name (or id/dir) targets that session (and needs `--launcher <script>`); a name that resolves to an executable launcher switches the current directory's session, or creates one there when the directory has none (`= vc <script>`). `--fresh` / `--resume-id` / `--arg` / `--env` / `--attach` / `--no-attach` work as on `restart`. `vcs` used to be the `send` shortcut — that is now `vc s` (or `vibe-anchor send`).

### Multiple SSH / mosh clients on the same session

**Yes, they share it — no extra setup.** Any number of tmux clients can attach to one session (native tmux behavior):

- All clients see the **same screen**; keystrokes from one appear for the others.
- Each client's size is the minimum (keep terminals similar to avoid shrinking).
- Leaving detaches only you (`Ctrl-b d` or `vibe-claude d`); `list` shows `yes(2)` in ATTACHED for 2 clients.
- Mode semantics: the first client switches `auto→hold` and records `prev=auto`; while any client remains it stays `hold`; the last client leaving restores `auto` (the `client-detached` hook covers SSH drops and hard kills too).
- Force-kick all clients: `vibe-claude detach <target>`; hand control back to automation: `vibe-claude release <target>`.

### Directory renamed or moved?

- **While alive**: the process cwd follows the inode. `list` / `ensure` / `reconcile` detect "`@va_dir` no longer exists and the process cwd is now X", and update `@va_dir` + registry. The session name stays unchanged (keyed by the old hash).
- **Process died after rename**: `ensure` regenerates the launch script in the new directory and rebuilds the session.
- **Dead sessions**: tmux sessions whose pane exited (`dead`, with exit code) are kept visible in `list` and respawned by `ensure`; `reconcile` reports dead sessions with missing directories and orphan sessions missing from the registry (tmux `@va_*` metadata can self-heal the registry).
- Cleanup: `vibe-claude reconcile --prune-dead`.

### How to exit attach safely?

**Press `Ctrl-z`** (recommended; the va tmux binds `C-z` on the root table to `detach-client`): it detaches only your client and returns you to your previous terminal/outer tmux session; Claude keeps running in the background and `mode` is restored per the normal rules. `Ctrl-b d` also works, but avoid `Ctrl-C` / `Ctrl-D` (they interrupt or close Claude's input).
A 6-second hint bar shows: `离开：Ctrl-z 或 Ctrl-b d · 关闭：vc k <会话> [<会话2>] · 回看：PageUp/PageDown 或 C-b [`.

### Killing sessions

```bash
vc k <session>             # close directly (no prompt when no client attached and not hold; asks selectively when attached or hold)
vc k -f <session>          # -f/--force: skip selective confirmation and the AI sub-shell guard
vc k <s1> <s2> ...         # close several sessions at once (validated up-front; any invalid/denied aborts all)
vc k                       # omit target when the current dir has exactly 1 session
vc k <substring>           # unique substring match
vck '*'                    # wildcard: close every session in the current dir (* ? [...]; e.g. va-vibe-anchor-* / va-*-[12])
vck '*' --all              # wildcard across all managed sessions (patterns containing / match by directory path)
vc k 'va-*' -f             # -f skips selective confirmation; one prompt for a multi-match wildcard
vc kill <session> -f       # legacy -y/--yes is still accepted, same as -f
```

- **Wildcards**: `*` any length, `?` one char, `[...]` character class (`[12]`, `[a-z]`, `[!0-9]`). Without `--all` they only match **sessions bound to the current directory** (`vck '*'` won't kill another project's sessions); a pattern containing `/` matches by absolute directory path and goes global automatically; `--all` matches all managed sessions. Wildcards only match vibe-anchor-managed sessions (`va-*`), never temporary `va-view-*` sessions. Zero matches is an error, not a silent "closed 0".
- **Why `vck *` isn't expanded by the shell first**: `install` adds a no-glob wrapper (bash `alias` + `set -f`, restoring your original glob state afterwards and after Ctrl-C) to `vck` / `vc` / `vibe-anchor` / `vibe-claude` in `~/.local/bin/vibe-anchor-shell.sh`. `*` reaches the program as-is, no quoting needed.
- Without the shell hook (bare binary or another shell), quote wildcards yourself: `vck '*'`.
- Close = `tmux kill-session` + remove launch script + drop from registry; `list` hides it and `ensure` won't resurrect it.
- In the TUI (`va`), select a session and press `x` → `y` to confirm; `d` only detaches.
- To leave temporarily and keep it running: `Ctrl-z` / `Ctrl-b d`; `vc detach <session>` kicks all clients from outside.

> If you are already inside an outer tmux: `vibe-claude attach` opens a separate view session (`va-view-<target>-<ttyhash>`) for **the attaching client** and `switch-client -c <client_tty>` only that client. The view disables the outer prefix (`prefix None` / `prefix2 None`) so keys pass through to the inner va tmux.
> - Multiple mosh clients sharing a session each get their own view + inner client; `Ctrl-z` leaves only your own and returns to your own outer session (no `switch-client` jumping to the most recent client).
> - `destroy-unattached off` on views (**since v3**): a dropped client no longer destroys the view immediately, avoiding the "terminal suddenly closed" path.
> - **Abnormal view exit no longer kicks you out of the outer tmux**: views use `remain-on-exit on` + `detach-on-destroy off` + `destroy-unattached off` (guard `@va_view_guard=v3`) and a `pane-died` hook runs `vibe-anchor _view-cleanup` outside the view to switch your client back, show a one-line reason, and remove the shell.
>   - Normal `Ctrl-z` exit: `_view` finishes cleanly and marks `@va_view_phase=ended`; cleanup removes the shell silently.
>   - `_view` dies during setup or mid-run: cleanup switches back with the reason (or `@va_view_err`) and logs `view.cleanup` / `view.cleanup_done`.
>   - Client disconnect (mosh drop / terminal closed): the view stays, `_view` exits and `pane-died` cleanup removes the shell; `view.guard_cleanup` records the fallback sweep done by `ensure` every minute.
>   - If you already left the view yourself, cleanup won't touch your terminal.
> - All four guards are re-applied on every attach, and `ensure` sweeps existing `va-view-*` sessions every minute to retrofit old views.
> If a view is ever left behind (e.g. outer client killed): `ensure` cleans it up; `tmux kill-session -t va-view-*` also works.

### Status bar marker

`claude-code-status-skills`' status bar script was extended: vibe-anchor launch scripts export `VIBE_ANCHOR_SESSION=va-...`, and the second segment (launcher name) appends ` [va]`:

```
example-model | cc-agent-003 [va] | shop-web | ...
```

Non-managed sessions have no `[va]`. The fallback also recognizes `TMUX` pointing to `/tmp/tmux-<uid>/va`. `STATUSBAR_ANCHOR_MARK` changes the marker text.

### Goal mode (`/vibe-goal`, powered by the standalone `vibe-goal` engine)

As of the two-repository split, the goal engine lives in its own repository, [`vibe-coding-labs/vibe-goal`](https://github.com/vibe-coding-labs/vibe-goal) (a private repository while the split is being tested), as the standalone binary `vibe-goal`. `vibe-anchor` no longer contains the goal engine: `vibe-anchor goal …` is a thin bridge that finds `~/.local/bin/vibe-goal` (or `vibe-goal` on `PATH`) and forwards all arguments and the exit code; `vibe-anchor start --no-attach` calls `vibe-goal kickoff --session <session> --session-id <claude-session-id>`, `vibe-anchor attach` calls `vibe-goal human-attach --session <session> --session-id <claude-session-id> --pid <pane-pid>` (pause that session's goal while a human is attached), and the tmux `client-detached` hook calls `vibe-goal human-detach --session <session> --pid <pane-pid>` (resume after the last human leaves). Stale `client-detached` hooks that omit `--session` are detected by `vibe-anchor doctor` and upgraded on the next attach or `vibe-anchor doctor --fix`.

Install the engine with `vibe-goal`'s `install.sh` (`~/.local/bin/vibe-goal` + `vibe-goal install`), then use either the `/vibe-goal` slash command or the CLI:

`vibe-goal` is a goal-driven execution loop: decompose a goal → budget (**turns / tokens / minutes**) → every acceptance criterion needs evidence → Stop hook auto-continues → passing validation advances to the next task.

```bash
vibe-goal install                 # install /vibe-goal slash command + hooks into settings.json (idempotent)
# `vibe-anchor goal <anything>` delegates to `vibe-goal <anything>` (same arguments, same exit code)
# In Claude Code (after new/reloaded session):
#   /vibe-goal build the todo API       → full auto: plan → research → tasks → start → work immediately
#   /vibe-goal plan "build the todo API" → create goal + 3~8 tasks (criteria / validate)
#   /vibe-goal approve                   → approve the plan
#   /vibe-goal start --turns 100 --tokens 5m --minutes 4h
#   /vibe-goal status | current | evidence --criterion 1 "..." | achieve | block "reason" | pause | resume | extend --tokens 5m | abandon | clear
#   /vibe-goal phase [list|next|note|skip|reset] | review [--note verdict] | retro | verify | audit | insights | finish
# CLI equivalents (via `vibe-goal` directly, or `vibe-anchor goal …` which delegates to it):
vibe-goal plan "goal"
vibe-goal task-add --title "..." --desc "..." --criteria "c1;;c2" --validate "cargo test" \
    [--methodology tdd|debug|refactor|review|standard|light] [--phases "a;;b;;c"] [--kind feat|fix|docs|...] [--risk low|medium|high]
vibe-goal approve
vibe-goal start --turns 100 --tokens 5000000 --minutes 240
vibe-goal status
vibe-goal evidence --criterion 1 "test output"
vibe-goal achieve
vibe-goal hook             # Stop hook entry (called by Claude Code; no manual use)
vibe-goal kickoff --dir D --session S [--session-id ID]  # bridge: start-now prompt for that session's pursuing goal (called by vibe-anchor start)
vibe-goal human-attach --dir D --session S [--session-id ID] [--pid P] [--dry-run]  # bridge: pause that session's goal while a human attaches
vibe-goal human-detach --dir D --session S [--session-id ID] [--pid P]              # bridge: resume that session's goal after the last human leaves
```

Key mechanisms (inspired by `lokafinnsw/claude-code-goal-mode`, rebuilt in pure zero-dependency Rust):

- State lives in the project under `.vibe-anchor/goal/sessions/<session_id>/` (with `.vibe-anchor/.gitignore`), one isolated tree per Claude Code session (`state.json`, `handoff.md`, `archive/`, `report.md`, `retro.md`, `review-<task>.md`), surviving compaction and restarts; in directories/sessions without a goal the hook is a no-op. The session id comes from `--session-id`, `CLAUDE_CODE_SESSION_ID`, or the hook JSON `session_id`; a legacy single `.vibe-anchor/goal/state.json` is migrated automatically on first access.
- **Project & session isolation**: one state per (project root, Claude Code session); subdirectories redirect to the project root (upward lookup stops at the nearest `.git` boundary), and multiple sessions in the same project never read, write or drive each other's goal. Stop/SessionStart hooks prefer `VIBE_ANCHOR_DIR`, then the nearest state within the cwd's project boundary, and use the hook JSON `session_id`. State reads/writes hold the session's `state.lock` (flock) with read-modify-write inside the lock; slow validate runs outside the lock and merges inside; all artifacts use unique temp files + atomic rename. Manual `vibe-goal watchdog` handles only the current project; `--all` and the systemd timer scan every `(dir, session_id)` independently. `rotate`, `kickoff`, `human-attach` and `human-detach` resolve the target session by `--session-id`/`--session`/`--pid` and refuse ambiguous cross-session targets.
- **Three-dimensional budget**: `--turns N`, `--tokens N` (`5000000` / `5m` / `500k`; counts `input+output+cache_creation+cache_read` from the transcript, incrementally and deduplicated by `message.id` — one assistant message is split into thinking/tool_use/text records with identical usage, naive summing overestimates ~1.76x), `--minutes N` (`240` / `240m` / `4h`; paused time excluded). Any axis exhausted → `budget-limited`; `goal extend` adds budget.
- **Real acceptance gate (validate ≠ done)**: with criteria, every criterion requires `goal evidence --criterion N "..."` (or `<evidence criterion="N" note="..."/>` tags), otherwise `achieve` is rejected listing what's missing.
  - `validate` can auto-cover **only criterion 1**, and only after passing **`min_validate_rounds` consecutive rounds** (default 2; `task-add --min-validate-rounds N`; a failure resets it).
  - Criterion 2+ always needs real evidence — no "validate is green so check everything".
  - **Quality gate**: `goal achieve` runs validate again and rejects on failure; hook auto-achieve requires `validate_passes >= 1`.
  - **Observability event log**: `~/.local/state/vibe-anchor/events.log` (JSON Lines, 10 MiB rotation) records every state-changing action — `attach.begin`/`attach.mode`/`attach.end`, `view.start`/`view.spawn`/`view.attach_failed`/`view.end`, `view.cleanup`/`view.cleanup_done`/`view.switch_back`, `view.guard_cleanup`, `detach`, `kill`, `restart`, `release`, `guard.blocked`, `ensure.dead_session`/`ensure.respawn`/`ensure.start`, `goal.rotate`/`session.rebuild_kill` — with time, pid/ppid, `role` (claude/human), `caller_session`, full argv, attached/mode before the action. View with `vibe-anchor events [--session name] [--tail N]`; filter with `--event`/`--grep`/`--since`/`--until` and get per-event counts with `vibe-anchor events --summary [--json]`; check it first when debugging "session suddenly exited". Every CLI subcommand also records a `cmd` event (`sub`/`exit_code`/`duration_ms`/`error`), and the panic hook records a `panic` event (`message`/`location`). One command to collect a shareable diagnostics bundle: `vibe-anchor bug-report` (alias `va diag`; `--json` for machine-readable output; secrets are scrubbed). AI/Claude sub-shells (`CLAUDECODE`/`VIBE_ANCHOR_SESSION`) are blocked (`guard.blocked`) from detach/kill/release/restart on attached or `hold` sessions unless `VIBE_ANCHOR_AGENT_FORCE=1`. Inner `_view` attach retries twice and shows the failure reason to the outer client.
- **Evidence quality**: `goal evidence` rejects too-short (<8 chars) or filler evidence (`done`/`ok`/`完成`/`全部完成，测试通过`…); it must contain a verifiable anchor (existing file path / command / output number, e.g. `cargo test --release passed exit 0`, `src/x.rs:10`); the same sentence cannot be reused within or across criteria; `.validate` auto c1 and tag evidence carry an `auto` marker; `goal verify`/`audit`/`status`/`report` show evidence pass rate, duplicates, coverage, and auto/human split.
- **Full workflow**: the continuation prompt asks you to work like a full team ("research → plan → implement → build → test → self-review → deliver"), not minimal steps; `goal start` prints the same quality bar.
- **First-round action**: `goal start` names the current task and asks to start now; `vibe-anchor start --no-attach` injects a short "start now" prompt when a pursuing goal exists (SessionStart context only fires at session start); SessionStart hook also injects the full goal + current task + criteria.
- **Auto-continue**: the Stop hook returns `{"decision":"block","reason":<task + criteria + evidence + next steps + context check>}` while `pursuing` with budget, so Claude Code continues immediately in the same session. Also reads agent tags `<task-status>achieved|blocked</task-status>` / `<blocker>..</blocker>` (ignores code blocks).
- **Session rebinding**: after restart / `--resume` a changed session_id rebinds automatically and logs history. `vibe-anchor switch <target> --launcher <B>` (or `vibe-anchor restart <target> --launcher <B>`) swaps the launch script in place inside the same tmux session and (for `claude`/`cc-*`) `--resume`s the old Claude session id, so the same conversation and its `.vibe-anchor/goal/sessions/<session-id>/` goal tree continue; `--fresh` / `--resume-id <sid>` / `--arg` / `--env K=V` control the rest.
- Key: Claude Code allows only 3~4 consecutive Stop-hook blocks by default; vibe-anchor launch scripts export `CLAUDE_CODE_STOP_HOOK_BLOCK_CAP=1000` (sessions created by `vibe-claude new/start`; manual `claude` sessions must set it).
- **Human takeover pauses**: `vc attach` sets that session's pursuing goal to `paused` (`paused_by=human-attached`, history), so the Stop hook steps aside; the last client detaching (`client-detached` hook → `vibe-goal human-detach --dir <dir> --session <session> --pid <pane-pid>`) resumes `pursuing` (history `human-released`). Multiple clients keep it paused until the last leaves; manual `goal pause` is not auto-resumed.
- **API retries don't disturb**: `status.rs` detects Claude Code retry lines as `State::Retrying` (`vc list`/TUI shows `[retrying] API 重试中（503 ... retrying in 19s · attempt 50/100）`); watchdog returns `ok` (no delivery, no rotate, no Esc), `keep` skips too; `Goal paused after 3 automatic retries` counts as `idle`.
- **Token cost control (4 layers, measured)**: on this machine a 349-turn session averaged 293k context, 102M cache_read total (29k→500k, 0 auto-compactions), continuation prompt boilerplate ~2000 chars; in the previous goal, 17 of 44 model turns (38% of context, 9.55M/24.7M tokens) were pure management commands (phase next ×21, achieve ×7, evidence ×5, review ×2).
  1. **Lightweight continuation prompt**: the Stop hook defaults to the compact version (~617 chars: current phase / missing criteria / validate state / budget / context warning / one-line rules); the full guide only appears once at SessionStart and `goal start`; `GOAL_PROMPT=full` or `state.compact_prompt=false` reverts.
  2. **Context auto-compaction**: Claude family (claude / cc-*) launch scripts export `CLAUDE_CODE_AUTO_COMPACT_WINDOW=150000` (`[limits] auto_compact_window`, 0 disables, `[env]` overrides; non-Claude launchers skipped) — keeping per-turn cache_read under 150k instead of 300–500k.
  3. **`goal start` context check + no rotate retry**: `goal start` reads the latest transcript context and warns above the rotate threshold; a rejected `goal rotate` (attached/hold) tells you **not to retry** (each retry burns a full turn) and to fix after detaching.
  4. **Batched management commands**: `<evidence criterion="N" note="..."/>` tags (written by the Stop hook, zero CLI calls) or one batch `goal evidence --criterion 1 "…" --criterion 2 "…"`; `goal phase next --all` advances remaining phases (auto-generating review output if missing; verify still requires validate; strict unchanged); `goal finish [--note text]` does the whole close-out in one call (validate to the required consecutive rounds → remaining phases incl. review → evidence gate → achieve → next task).
- **Token & context awareness**: state tracks the latest request context tokens (`input+cache_creation+cache_read`, `context_tokens`) and peak (`context_peak_tokens`) — 98.5% of tokens are cache_read. Context ≥ **150k tokens** (`GOAL_ROTATE_CONTEXT_TOKENS` overrides, `<=0` disables) or transcript ≥ 40 MiB triggers the 【上下文将满】 warning in prompts/status and in watchdog auto-rotate. The prompt includes 【省 token 规则】: don't re-read big screenshots/images (prefer scripted DOM/style/text assertions), read only tails/key lines of big output, grep before reading, don't repeatedly read/write whole files, run the full test suite once, keep evidence to "file:line + command + output digest". `goal audit`/`report` add efficiency metrics: tokens per evidence / completed task, context peak, deduped record count.
- **Context self-healing (rotate)**: the prompt shows "context tokens / peak / rotate threshold (150k tokens or 40 MiB) / transcript MiB / block count"; above threshold it appends 【上下文将满】 — record evidence/achieve first, then `goal rotate`: **archive old transcript to `.vibe-anchor/goal/sessions/<session_id>/archive/` → write `.vibe-anchor/goal/sessions/<session_id>/handoff.md` (goal/current task/criteria/evidence/done points/next steps) → kill old session → rebuild with the same key and `--va-fresh` launch script**; `rotate` locates the session by `--session-id`, tmux binding or `/proc` and refuses an explicit id that does not exist; the new session's SessionStart/Stop prompt starts with 【先读交接记录】 `handoff.md`, keeping all progress.
- **Watchdog delivery dedupe + backoff**: `GoalState.recent_deliveries` (kind+digest+ts, max 20); same kind+digest within `DELIVERY_DEDUP_SECS=600s` is sent once (`ok` + `deduped：...`); nudge threshold backs off by `turns_since_progress` (+600s every 3 turns, max +1200s).
- **Infinite-loop protection**: ≥30 consecutive blocks and ≥45 minutes since real progress (evidence/achieve) → auto `paused` (`auto-paused`) and releases. Watchdog also auto-pauses (`paused_by=nudge-stalled`) after **`GOAL_MAX_NUDGES`** (default 3, `<=0` disables) consecutive no-progress nudges.
- **Multi-session binding guard**: `GoalState.bound_tmux_session` stores the `VIBE_ANCHOR_SESSION` from start; hook/SessionStart only accept calls from the same tmux session (empty binding / no env is allowed; session_id changes still rebind). Prevents an old `--continue` session from stealing back a rotated clean session.
- **Machine-wide `goal insights [--json] [--top N]`**: read-only scan of all registry directories' `.vibe-anchor/goal/sessions/<session_id>/state.json` + `~/.local/state/vibe-goal/goal-watchdog.log`; outputs lifecycle distribution, token ranking, nudge/rotate hot spots, evidence length inflation, goals missing token data, long-stalled pursuing goals, and data-driven suggestions.
- **Single-turn token sync**: `goal achieve` / `status` / `current` / `audit` call `sync_transcript_tokens` before reading, so single-turn goals also show real usage.
- **Fallback driver `goal watchdog`**: `--once` (default) / `--loop` (`--iterations N`, 0 = forever). Defaults to the current project; `--all` scans all projects (systemd timer):
  - `dead` → report + hint `vibe-anchor ensure`; `missing` → report; `idle` > `--stall-secs` (default 600) → inject continuation prompt (`nudged`); `waiting` → `needs-human`, never answer for you; JSON output per round (`goal/dir/session/session_id/cursor/turns/action/note`); multiple sessions in the same directory are processed independently, deduplicated by `(dir, session_id)`.
  - `--auto` (`vibe-goal install` adds `vibe-goal-watchdog.timer` every 2 min `--once --auto --all`): rebuild dead/missing (`--continue`); idle + transcript over rotate threshold → auto rotate; idle past threshold → deliver; non-ok entries go to `~/.local/state/vibe-goal/goal-watchdog.log`.
- **Stall awareness**: prompt shows "N turns since progress"; ≥5 turns no new evidence adds 【停滞警告】; ≥15 adds 【严重停滞】; remaining turns ≤3 adds 【预算将尽】.
- **Document placement convention**: prompts (full/compact continuation, kickoff, slash, help), phase requirements, and `report.md` / `retro.md` / `review-<task>.md` all state where documents go — process artifacts (report/retro/review/handoff/audit) stay in `.vibe-anchor/goal/sessions/<session_id>/` and never enter the repo; long-lived docs go to `docs/<category>/YYYY-MM-DD-<slug>.md` (`plans`/`audits`/`design`/`ops`/`guides`/`notes`/`archive`), `docs/` root holds only `docs/README.md`, every new doc adds an index line, superseded docs move to `docs/archive/`. `achieve`/`finish` print a suggested archive path derived from the task kind (`docs→guides`, `fix→ops`, else `design`; goal-level → `audits`).
- **Delivery report**: on `achieved`, generated at `.vibe-anchor/goal/sessions/<session_id>/report.md` (goal/tasks/criteria+evidence/validate/duration/history); `goal report [--print]` anytime.
- **Self-review checklist & evidence hardening**: prompt includes 【自审清单】 (criterion-by-criterion / full regression tests / edge & error cases / no leftover TODOs / evidence traceable to each criterion); `goal evidence` also rejects filler sentences, repeated single chars (`11111111`), and short evidence without anchors (<24 chars with no path/command/number). Auto-achieved tasks (tag/hook) are marked `auto_achieved`, show `[achieved/auto]`, and report.md notes coverage/evidence/validate rounds/completion mode.
- **Task quality checks**: `task-add` warns on tasks without criteria/validate; `goal start` checks and warns on weak tasks.
- **Phase gates (methodology workflow)**: `task-add --methodology <name>` or `--phases "a;;b;;c"` (custom). Built-ins: `standard` (research→plan→implement→review→verify→retro), `tdd` (red→green→refactor→review), `debug` (reproduce→hypothesis→fix→regression→verify), `refactor` (baseline→step→verify), `review` (checklist→findings→fix→verify), `light` (implement→verify). `goal phase list|next [note]|note <note>|skip <reason>|reset` controls phases; **`achieve` is rejected if phases are incomplete** (hook auto-achieve and `<task-status>achieved</task-status>` also gated); `review` needs `goal review` output (or next with note); `verify` requires validate passed.
- **Task grading & adaptive gates**: `--kind` (feat/fix/refactor/docs/chore/test/perf/security) and `--risk` (low/medium/high) derive gate strength:
  - `strict` (risk=high or kind=fix/security): no skips, `regression` must pass, validate 3 rounds, review artifact required;
  - `standard`: validate 2 rounds, review/verify mandatory;
  - `light` (risk=low or docs/chore without explicit methodology): light template, validate 1 round, only verify mandatory.
  `status` shows `kind/risk[gate]`; `goal current` shows methodology/phases/phase; `task-add` prints grading/phases.
- **Review & retro**: `goal review [--note "approve/needs-change：…"]` writes `.vibe-anchor/goal/sessions/<session_id>/review-<task>.md` (diff/status + 7-point checklist + criteria/evidence); `goal retro [--print]` writes `retro.md` (what was done / stuck / how to avoid / methodology efficacy / stats); report.md adds a methodology & phases table; handoff.md includes methodology/grade/phase progress.
- **True budget metering**: `tokens` counts `input+output+cache_creation+cache_read`; `goal start` baselines from the project's latest transcript; prompts/`status` show 3-axis percentages with 【预算将尽】 at ≥80%; watchdog marks exhausted pursuing goals `budget-limited`; `extend` re-evaluates.
- **High-quality validate gate**: `achieve` (manual and hook) requires `min_validate_rounds` consecutive passes (standard 2 / strict 3 / light 1); validate timeout defaults to **120s** (`GOAL_VALIDATE_TIMEOUT`; kills the whole process group); failures store the tail in `Task.last_validate_error` and show 【validate 上次失败】; `goal install` raises the Stop hook timeout to 130s.
- **Review freshness & verify**: `goal review` records a workspace change fingerprint; changing code after review rejects `phase next` in review phase; `goal verify [--task Tx]` prints per-item PASS/FAIL without changing state; evidence referencing a missing path warns; `goal audit [--json]` prints the run audit and writes `audit.json` (per-session); report.md includes 【验收自检】 and 【预算与运行审计】.
- `vibe-goal uninstall` (or `vibe-anchor goal uninstall`) removes the slash command and Stop/SessionStart hooks.

### Other ways to keep Claude Code working

1. **`vibe-anchor keep`** (recommended fallback): `vibe-anchor keep --all --stall-secs 600` checks each session: `Goal paused ... send a message to continue` → send `continue`; `waiting` → never answer, report `needs-human`; `idle` past threshold → send `continue`; `working` but screen frozen past threshold → `Esc` then `continue`. `--dry-run` only observes; cron/systemd friendly; `--json`.
2. **Timebox Stop hook** `~/.claude/hooks/timebox-guard.sh`: after activation (`printf '60\n目标\n' > ~/.claude/timebox-active`; cancel with `rm`) it blocks stopping for N minutes (`MAX_BLOCKS=60`).
3. **goal-mode plugin** (`/goal-mode:*`, from `lokafinnsw/claude-code-goal-mode` v3.0.9): `/goal-mode:goal-plan "task"` → `goal-approve-plan` → `goal-start --max-iter N --token-budget N --time-budget 8h`; state in `.claude/goals/active/`; coexists with `/vibe-goal`.
4. **Ralph Loop plugin** (`claude-plugins-official/ralph-loop`): Stop hook re-feeds the prompt until the completion promise or `--max-iterations`; `/ralph-loop "task" --completion-promise DONE --max-iterations 50`, `/cancel-ralph`.
5. **Claude Code background sessions**: `claude --bg` + `claude agents` / `claude attach <id>` / `claude logs <id>` / `claude respawn <id>`.
6. **`vibe-anchor run <target> --compact "task"`**: waits for idle (or `/compact`) then delivers — good for scripts/timers.
7. **`/loop`** (built-in skill, if available): pair long loops with `autoCompactWindow` (see above) to avoid hitting the context limit.
8. **Session-level webhook/auto drivers**: external hooks (Stop/UserPromptSubmit/SessionStart) can orchestrate, but won't continue Claude on their own.

### Terminal experience (every anchored session behaves like a normal terminal)

- **No tmux green status bar** (`status off`): only Claude Code's own footer remains.
- **Two tmux layers don't clash**: va uses `prefix2 C-a` (`C-b` stays the default prefix).
- **More than one screen of scrollback**: `history-limit 50000` (set globally before pane creation; existing old sessions need `doctor --fix` then rebuild). `PageUp`/`Shift+PageUp` enter copy-mode and scroll up; `PageDown`/`Shift+PageDown` scroll down in copy-mode; `q` exits. `C-b [` (or `C-a [`) works too. With `mouse off`, the mouse wheel is handled by the terminal (iTerm2 scrolls its own buffer), not tmux history.
- **Mouse/copy goes to your terminal (`mouse off`)**: drag-select copies natively (iTerm2: drag to copy, `Cmd+V` to paste). Keyboard copy-mode still works: `C-b [` → `C-Space` → arrows → `y` (OSC52 `set-clipboard on` puts it in the terminal clipboard). `vibe-anchor doctor` checks `mouse off` + `set-clipboard on`; `doctor --fix` and any `start/new/attach` re-apply it (`mouse on` left on old servers is reset to `off`). If your `~/.tmux.conf` sets `mouse on`, va loads it at server start and then re-applies `off` on `doctor --fix` / attach.
- **Size adapts**: `window-size latest`; attach adapts to the client (35×120 → pane 120×35).
- Your `~/.tmux.conf` is not overwritten, but the va server loads it and then applies `mouse off` / `set-clipboard on`.

## Other commands

```bash
# Deliver / inspect without touching the terminal
vibe-anchor prompt "run unit tests and fix failures"   # current dir session (creates with default launcher if none)
vibe-anchor send   <target> "text"              # existing session, force send
vibe-anchor run    <target> --compact "task"     # /compact first, wait idle, then send
vibe-anchor capture <target> --lines 40
vibe-anchor anchor  <target>                     # PNG screenshot -> ~/.local/state/vibe-anchor/outputs/

# Lifecycle
vibe-anchor release <target>      # hand back to auto (refused while working; VIBE_ANCHOR_FORCE=1 overrides)
vibe-anchor detach  <target>      # detach all clients (remote safe exit)
vibe-anchor restart <target>      # relaunch (same directory key, keeps original launch args); in an interactive terminal it attaches right after the restart (one command instead of `vck <target>` then `vc <script>`)
vibe-anchor restart <target> --launcher cc-opencode   # switch to another launcher script in place; auto-adds --resume <old Claude session-id> for claude/cc-* so the same conversation (and its vibe-goal session) continues
vibe-anchor switch cc-opendesign-004                  # shorthand: switch the current directory's session to 004 and attach (same as the restart line above; alias `sw`; also `vcs cc-opendesign-004`)
vibe-anchor switch <target> --launcher cc-opendesign-004  # switch a specific session; a non-session target that names a launcher creates one in the current dir (`vc <script>`)
vibe-anchor restart <target> --fresh                  # switch launcher and start a brand-new conversation (no --resume/--continue)
vibe-anchor restart <target> --resume-id <sid>        # switch launcher and resume a specific Claude session id
vibe-anchor restart <target> --arg --model=... --env GATEWAY_URL=...  # extra launcher args / env vars (repeatable)
vibe-anchor restart <target> --attach                 # also attach when running from a script/pipe; --no-attach does the opposite (restart only, never enter)
vibe-anchor restart <target> --dry-run                # print what would happen (target launcher, resumed session, attach or not) without changing anything
vibe-anchor kill <target> [<t2> ...] [-f]  # close and remove (multiple targets; wildcards * ? [...]; dir-scoped by default, --all global; selective confirm unless -f; omit = current dir)
vibe-anchor recover             # registry vs actual tmux state
vibe-anchor ensure              # respawn missing/dead sessions from registry (timer every minute)
vibe-anchor ensure --dry-run
vibe-anchor rename  <target> <new-name>

vibe-anchor doctor [--fix]      # checks: tmux, claude, cc-* launchers, linger, Pillow, detach hook…
vibe-anchor events --summary    # per-event counts (total/failed/by_event); --json for scripts
vibe-anchor bug-report          # one-shot diagnostics bundle (alias `diag`; secrets scrubbed)
vibe-anchor config              # effective config
```

Running `va` with no arguments in an interactive terminal opens the TUI:

- **Two views**: `v` toggles **row view** (table: STATE/DETAIL/LAUNCHER/MODE/ATT/IDLE/UPTIME/BUSY/last active/SESSION) and **tree view** (grouped by directory: `▾ /tmp/va5proj/ → ▾ sub/ → ▾ a/ → · va-xxx`, directory nodes show session counts).
- **`list` / `vc l` table**: one line per session, separated by rules; overflowing cells truncate instead of wrapping; widths adapt to the real terminal (<140 cols switches to compact columns STATE/SESSION/LAUNCHER/MODE/IDLE/DIR; wide terminals show all 11 columns with extra space for DIR); SESSION shows the name once (short index still works).
  - `IDLE`: how long the current state has lasted (Chinese durations like `9分钟`, `1天2小时`).
  - `UPTIME`: session age.
  - `BUSY`: cumulative working time (not a timestamp).
  - `最后活跃`: relative time (`刚刚` / `x分钟前` / `x小时x分钟前` / `x天x小时x分钟前`).
  - **Single-chain directory merging**: merges chain segments with no sessions and a single child directory into one row to save vertical space.
- **Tree fold/unfold**: `←` fold (or jump to parent), `→` unfold (or enter first child), `Space`/`Enter` toggle on directories (`Enter` on a session attaches), `z` fold/unfold all.
- **Paging/scrolling**: `↑↓/jk` select, `PgUp/PgDn` page, `g/G` first/last; title shows `[start-end/total]`; auto-slows refresh past 150/60 sessions (2.5s / 1.5s / 700ms).
- **Filter**: `/` keyword (session/dir/launcher/state), `Esc` clears.
- Others: `Enter` attach, `s` send `continue`, `h` hold/auto, `d` detach, `x` close (`y` confirm), `p` PNG, `n` new (`dir launcher`), `r` refresh, `q` quit.

## Using `va` inside Claude Code sub-shells

Claude Code's Bash tool is a non-interactive sub-shell inheriting `TMUX=/tmp/tmux-1000/default,...`. The `~/.bashrc` hook only affects such sub-shells:

- automatically runs `env -u TMUX -u TMUX_PANE` before `va` / `vibe-anchor`, avoiding wrong "inside tmux" detection or wrong server;
- interactive tty opens the TUI with `-t`, non-tty (pipes/scripts) runs directly;
- your normal terminal is untouched.

## How state is detected

No Claude Code internals — pure `tmux capture-pane` screen text + tmux metadata:

| STATE | Detection |
|---|---|
| `retrying` | Active area at the bottom shows API retry lines: `503 Service temporarily unavailable · retrying in 28s · attempt 39/100`, `retrying in 1 min (1/3)`, `Goal still active · retrying in 15 min (3/3)`, or `正在重试`. **Takes priority over working** (retry screens also show `esc to interrupt`); only the bottom 3 active lines are checked, starting with a UI symbol `✻/∷/●` or API error wording, so historical mentions don't false-positive; `Goal paused after 3 automatic retries ... send a message to continue` is `idle`, not `retrying`. watchdog/keep never deliver, interrupt, or rotate `retrying` sessions |
| `working` | Bottom shows `esc to interrupt` (DETAIL marks `/goal 运行中` when `/goal active`) |
| `idle` | Shows `bypass permissions` / `shift+tab` / `❯` prompt |
| `waiting` | Shows `Do you want to proceed` / `Enter to confirm` etc. |
| `dead` | tmux pane exited (`remain-on-exit on`, with exit code) |

Non-Claude tools:
- **Codex TUI**: `idle` = `› Ask Codex to do anything` / `? for shortcuts` / `/model to change`; `working` = `esc to queue` or `Working` + `gpt-* … · /path`; `waiting` = `Do you trust the contents of this directory?` / `Press enter to continue`. DETAIL marks `（Codex）`.
- **OpenCode**: `idle` = `Ask anything` / `tab agents` / `ctrl+p commands`; `working` = `esc interrupt` / `ctrl+c interrupt` / `Thinking`. DETAIL marks `（OpenCode）`.
- Other CLIs / custom scripts: generic rules (`esc to interrupt` → working; `❯`/`bypass permissions` → idle); unknown shows `unknown` (watchdog only nudges `idle`).

## 24/7 reliability

1. Sessions live in a **dedicated tmux server** (socket `va`); every `va` command uses `-L va`, so your default sessions are safe.
2. `va ensure` runs from a systemd user timer every minute: respawns missing or dead sessions with their original args. `linger=yes` survives reboots.
3. Each session's launch command is frozen into `~/.local/state/vibe-anchor/run/<session>.sh` (0600; unsets `CLAUDE*`/`AI_AGENT`/`TMUX*`, keeps `ANTHROPIC_*`).
4. The tmux server installs a global `client-detached` hook: when the last client leaves and `@va_mode=hold`, it restores `@va_prev_mode`.
5. `va autostart <target>` installs `vibe-anchor-attach-<session>.service` to re-attach as a detached client after reboot.
6. `va start` / `va new` automatically add `--continue` when the directory has history in `~/.claude/projects/<slug>/*.jsonl` (avoids `No conversation found to continue` exiting); `--fresh` forces a new session.

## Context compaction (auto-compact)

- Claude Code assumes a 1M window for unrecognized third-party models; `cc-opencode*` sets `CLAUDE_CODE_AUTO_COMPACT_WINDOW=100000/200000`, while `cc-agent*` used to set nothing and long loops hit the 1048568-token upstream limit (`Input is too long`).
- Fixed via `~/.claude/settings.json`:
  ```json
  "modelSettings": { "example-model": { "autoCompactWindow": 200000 } }
  ```
  All `cc-agent-*` sessions now auto-compact at 200k (`/autocompact` shows `200k tokens (from settings)`).
- Temporary: `/autocompact 300k` in-session, or `vibe-claude start --env CLAUDE_CODE_AUTO_COMPACT_WINDOW=200000`, or `--autocompact 200000`.
- Separately, vibe-anchor launch scripts default `CLAUDE_CODE_AUTO_COMPACT_WINDOW=150000` for the Claude family (`[limits] auto_compact_window`, 0 disables, `[env]` wins).

## Session count & memory limits ([limits] + prune)

```toml
[limits]
max_per_dir = 20         # max live sessions per dir (0 = unlimited); start/new prunes first, then refuses
max_sessions = 200       # max live sessions globally (0 = unlimited; 100+ supported)
dead_ttl_secs = 3600     # how long dead sessions are kept (0 = no time cleanup)
idle_ttl_secs = 0        # how long idle+detached sessions are kept (0 = off; default off)
max_memory_mb = 0        # total RSS of managed claude process trees in MB (0 = unlimited); prunes oldest idle
```

- `vibe-anchor prune [--dry-run]` cleans per the rules and prints a report.
- `vibe-anchor ensure` (timer every minute) prunes first, then respawns missing sessions.
- **Protection**: `attached`, `mode=hold`, `working`/`waiting` are never auto-pruned; only expired `dead`, expired `idle+detached`, and oldest `idle+detached` over memory/count limits.
- Pruning also removes `~/.local/state/vibe-anchor/run/<session>.sh` and the registry entry.
- Same-dir multi-session: `vc new` always creates `va-<short-slug>-<n>` (next unused n); `vc attach`/`vc prompt` list names instead of silently picking the first.
- **Target shorthands (tab completion covers all)**: exact name, `<slug>-<n>` without `va-`, numeric index `n`, Claude `session-id` (full UUID or unique prefix), directory path, unique substring, **executable launcher script** (`cc-agent-001` / `cc-*` / `claude` / `./x.sh`). Completion merges sessions + scripts (sessions first, deduped): `vc cc-opend<TAB>` lists `cc-agent*`; `vc <slug>-<n><TAB>` / `vc 2<TAB>` lists sessions; UUID prefixes complete session ids only; input containing `/` completes executables only; works in `vc a <TAB>` / `vc --dry-run <TAB>` positions too.

## Not goals / known limits

- **Doesn't decide for Claude** (never answers permission dialogs); `hold/auto` is a mode marker for external automation (vibe-focus, scripts, hooks).
- Shortcut launchers (`cc-opencode` etc.) run their own health check and print session counts; `va` just runs them; if they exit, `list` shows `dead` + exit code and `va new` relaunches.
- Rebuilding after a crash starts a **new Claude session** (new id); to continue the old conversation use `/resume` in Claude, or rely on `--continue`. To switch launch scripts while keeping the conversation, use `vibe-anchor switch <new-script>` (current-dir session) or `vibe-anchor switch <target> --launcher <B>` (specific session): it swaps the script in place inside the same tmux session, `claude`/`cc-*` resumes the old session id automatically, and in an interactive terminal it attaches right afterwards, replacing `vck` + `vc` with one command.
- PNG is plain text rendering (no colors), Nerd icons replaced by ASCII.
- Detach inside attach with tmux `Ctrl-b d`; to change the prefix, configure `~/.tmux.conf` and source it into the va server (`tmux -L va source-file`).

## Configuration

`~/.config/vibe-anchor/config.toml` (optional, all defaults), sample in `examples/config.toml`:

```toml
[default]
launcher = "claude"
resume = true      # auto --continue when the directory has history
args = ["--dangerously-skip-permissions"]

[tmux]
socket = "va"      # dedicated socket by default; "" uses the default server
cols = 200
rows = 50

[launchers]
# custom aliases referenced as @name
# fast = "cc-opencode"

[env]
# environment variables injected into each anchored session (written to the 0600 script)
# CLAUDE_CODE_AUTO_COMPACT_WINDOW = "100000"

[limits]
max_per_dir = 20
max_sessions = 200
dead_ttl_secs = 3600
idle_ttl_secs = 0
max_memory_mb = 0
auto_compact_window = 150000   # CLAUDE_CODE_AUTO_COMPACT_WINDOW for claude/cc-* launchers (0 disables)
```

## File locations

- State: `~/.local/state/vibe-anchor/sessions.json`, `run/*.sh`, `outputs/*.png`
- Config: `~/.config/vibe-anchor/config.toml`
- systemd: `~/.config/systemd/user/vibe-anchor-ensure.{service,timer}`
- Goal mode (states shared by `vibe-anchor` and `vibe-goal`, per session): `.vibe-anchor/goal/sessions/<session_id>/{state.json,report.md,retro.md,handoff.md,audit.json,archive/}`
- Claude Code slash command & hooks: `~/.claude/commands/vibe-goal.md`, `~/.claude/settings.json`
- `vibe-goal` binary: `~/.local/bin/vibe-goal` (installed from [`vibe-coding-labs/vibe-goal`](https://github.com/vibe-coding-labs/vibe-goal))
- systemd watchdog (with `vibe-goal install`): `~/.config/systemd/user/vibe-goal-watchdog.{service,timer}`; log `~/.local/state/vibe-goal/goal-watchdog.log`

Long-lived documentation follows [docs/README.md](docs/README.md): `docs/<category>/YYYY-MM-DD-<slug>.md`,
`docs/` root holds only the index; process artifacts (report/retro/review/handoff/audit) stay in the
per-session goal directory above and never enter the repo.

## License

[MIT](LICENSE) © vibe-coding-labs
