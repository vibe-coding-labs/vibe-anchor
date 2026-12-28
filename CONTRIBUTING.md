# Contributing to vibe-anchor

Thanks for taking the time to contribute! This project is maintained in the
open and we welcome bug reports, documentation fixes, feature ideas and pull
requests.

## Ground rules

- **Be decent.** Read and follow the [Code of Conduct](CODE_OF_CONDUCT.md).
- **Report security issues privately.** See [SECURITY.md](SECURITY.md); do not
  open public issues for vulnerabilities.
- **Keep the binary dependency-light.** `vibe-anchor` is a single Rust CLI that
  should build offline after `cargo fetch`. Avoid heavy runtime dependencies.

## Development setup

Requirements: Rust (edition 2024, tested with 1.96+), system `tmux` (3.0+),
Node.js 20+ (only for the website).

```bash
git clone https://github.com/vibe-coding-labs/vibe-anchor.git
cd vibe-anchor
cargo build --release
cargo test --release
bash tests/completion.bats.sh

# website (optional)
cd website && npm ci && npm test && npm run build
```

Install your local build into `~/.local/bin` with `./install.sh`.

## Making changes

1. Fork the repository (or create a short-lived branch if you have write
   access; `main` is protected by CI).
2. Keep commits focused and explain **why** in the message.
3. Add or update tests for behaviour changes.
4. Run the full check suite before opening a PR:

   ```bash
   cargo fmt --check
   cargo clippy --all-targets -- -D warnings
   cargo test --release
   bash tests/completion.bats.sh
   ```

   (While clippy still has pre-existing warnings, CI runs it without
   `-D warnings`; fix warnings in code you touch.)

5. Update `README.md` and `README.zh-CN.md` when commands or behaviour change —
   the two are kept in sync; reviewers check that the sections still match.
   (Nothing automated covers this today, so an out-of-date pair is a review
   comment, not a red build.)
6. Describe user-visible changes in `CHANGELOG.md` under `[Unreleased]`.
7. Put long-lived docs where the layout convention says — see
   [Where documents go](#where-documents-go) below.

## Where documents go

`docs/` is organised by category, not flat. `tests/docs_layout.rs` enforces the
rules below (CI runs it), so a misplaced file fails the build instead of drifting:

- Long-lived docs go to `docs/<category>/YYYY-MM-DD-<slug>.md` — categories are
  `plans/`, `audits/`, `design/`, `ops/`, `guides/`, `notes/`, `archive/`.
- `docs/` root holds only `README.md`; no `*.md` may sit there directly.
- Every new doc adds one line to [docs/README.md](docs/README.md) under its
  category (title + one sentence + relative link).
- A doc whose conclusions were superseded moves to `docs/archive/` instead of
  being rewritten in place; the index notes what replaced it.
- Process artifacts of a goal run (`report.md`, `retro.md`, `review-<task>.md`,
  `handoff.md`, `audit.json`) stay in `.vibe-anchor/goal/sessions/<session_id>/`
  and are never committed — `.vibe-anchor/` is git-ignored.

## Pull requests

- Fill in the PR template: what changed, why, how it was tested, and which
  platforms you verified (Linux/macOS).
- One logical change per PR, please. Screenshots are welcome for TUI/website
  changes.
- CI must be green before merge.

## Reporting bugs

Use the bug report issue template and include:

- `vibe-anchor --version`, OS, `tmux -V`, and `vibe-anchor doctor` output;
- exact commands that reproduce the problem;
- expected vs actual behaviour, and relevant lines from
  `~/.local/state/vibe-anchor/events.jsonl` or `vibe-anchor capture`.

## License

By contributing you agree that your contributions are licensed under the
[MIT License](LICENSE).
