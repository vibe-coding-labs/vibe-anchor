## Summary

<!-- What changed and why? Link the issue if one exists (Fixes #NNN). -->

## How it was tested

<!-- Commands you ran, plus anything you verified manually (tmux/attach, TUI, website). -->

- [ ] `cargo fmt --check`
- [ ] `cargo clippy --all-targets`
- [ ] `cargo test --release`
- [ ] `bash tests/completion.bats.sh`
- [ ] Website: `cd website && npm test && npm run build` (if `website/` changed)

## Checklist

- [ ] README.md and README.zh-CN.md updated if commands/behaviour changed
- [ ] `CHANGELOG.md` updated under `[Unreleased]` for user-visible changes
- [ ] New/updated docs placed under `docs/<category>/` and listed in `docs/README.md` (see CONTRIBUTING.md, enforced by `tests/docs_layout.rs`)
- [ ] No secrets, tokens or private paths in the diff or screenshots
