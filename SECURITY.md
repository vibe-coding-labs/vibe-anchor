# Security Policy

## Supported versions

| Version | Supported |
| ------- | --------- |
| 0.1.x   | ✅        |

## Reporting a vulnerability

Please **do not** report security vulnerabilities through public GitHub
issues. Use one of these private channels instead:

1. GitHub private vulnerability reporting:
   open the repository's **Security → Report a vulnerability** tab at
   <https://github.com/vibe-coding-labs/vibe-anchor/security/advisories/new>;
2. If that is unavailable, contact the maintainers through the
   <https://github.com/vibe-coding-labs> organization profile.

Please include:

- a description of the vulnerability and its impact;
- steps to reproduce (proof-of-concept if available);
- affected version (`vibe-anchor --version`) and platform.

## What to expect

- We acknowledge reports within 3 business days.
- We will keep you updated on progress and coordinate a disclosure timeline.
- Once a fix is released we will credit you unless you prefer to stay
  anonymous.

## Release integrity

Release binaries published on GitHub are built by the
`.github/workflows/release.yml` workflow and accompanied by `SHA256SUMS` and
GitHub build provenance attestations. `install.sh` verifies the SHA-256 digest
before placing a binary in `~/.local/bin`.

## Scope

In scope: the `vibe-anchor` binary, `install.sh`, the release workflow, and
things like command injection through session names/launchers, unsafe file
permissions of generated run scripts, or unintended network egress.
Out of scope: vulnerabilities in third-party AI CLIs, `tmux`, `cargo`
dependencies without a demonstrated impact on vibe-anchor, and attacks that
require local root access.
