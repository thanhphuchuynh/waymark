# Contributing to Waymark

Thanks for helping. Bug reports, fixes, docs and design feedback are all welcome.

## Getting started

1. Read [docs/architecture.md](docs/architecture.md). It's one page.
2. Run the app with `cd app && pnpm install && pnpm tauri dev`.
3. Look for issues labelled **good first issue**.

## Before you open a pull request

- `cargo test --workspace` and `cd app && pnpm test` pass.
- `cargo clippy --workspace --all-targets -- -D warnings` is clean.
- After changing `app/src/apple`, `app/src/lib/render{Math,Mermaid}.ts` or the Mermaid or KaTeX version, run `apple/scripts/build-render-js.sh` and commit what it builds.
- **New behaviour comes with a test.** Bugs get a test that fails before the fix.
- Keep PRs small and focused. One change per PR is easiest to review.
- **Anything touching sync, crypto or the on-disk format:** explain the upgrade path in the PR description. People's notes depend on it.

## Ground rules

- Notes must never be lost. When in doubt, keep data and show an error instead of guessing.
- Waymark runs no server and collects no telemetry.
- The UI is the Orca-inspired dark layout in [the design doc](docs/superpowers/specs/2026-12-18-waymark-design.md). Bigger visual changes start as an issue with a mockup. How a feature goes from an issue to `main` is in [docs/README.md](docs/README.md).

By contributing, you agree your contribution is licensed under MIT OR Apache-2.0, like the rest of the project.
