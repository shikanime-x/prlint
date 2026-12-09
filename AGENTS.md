# Project

This project is bootstrapped from
[shikanime-labs/devlib](https://github.com/shikanime-labs/devlib) using the
`rust` devenv profile. It uses Nix flakes with devenv for a reproducible
developer environment.

**Language:** Rust (edition 2024)

## Environment

- Enter the dev shell with `direnv allow` (or `nix develop`)
- The shell provides cargo, clippy and rustfmt
- Run `cargo fmt`, `cargo clippy` and `cargo test` before submitting
- CI (`.github/workflows/ci.yaml`) runs `cargo fmt --check`,
  `cargo clippy --all-targets -- -D warnings` and `cargo test` on every pull
  request

## Commit Style

- Plain-text capitalized title, no conventional-commit prefix
- Body with labels: `Design:`, `Related:`, `Closes #`
- Keep Markdown lines wrapped at 80 columns and run `nix fmt` before shipping

## Protect `main`

- Require 1 approving review
- Require linear history (no merge commits)
- Require signed commits
- Squash and rebase merge only

_Licensed under Apache-2.0. Run `nix flake check` before submitting._
