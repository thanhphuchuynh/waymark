# Waymark Plan 5: Markdown export and release

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** Users can get every note out as plain `.md` files, once or kept mirrored, and the repo is ready for a public open-source launch: README, contributing guide, architecture doc, CI on three operating systems, and release builds.

**Spec:** docs/superpowers/specs/2026-12-18-waymark-design.md, sections Export, Success, and Distribution.

## Review Focus

1. **Titles with `/`, `..`, `:` or reserved names, or empty titles:** they must never write outside the export folder. Task 1.
2. **Two notes with the same title in one notebook:** both are exported. Task 1.
3. **Re-exporting to a folder that holds the user's own files:** only files Waymark wrote earlier may be removed. Task 1.
4. **Images in exported notes:** the image is copied and the link rewritten relative to the file. Task 1.
5. **Trashed notes:** not exported. Task 1.

### Task 1: `Vault::export_markdown(dest) -> Result<ExportReport { written, removed }>`

- Each note is written to `<notebook path>/<title>.md`, with YAML frontmatter holding id, title, tags, status, created and updated.
- Images go in `_images/` and are linked relatively.
- `.waymark-export.json` lists the files written, so the next run deletes only stale ones.
- Tests go in `crates/core/tests/export.rs`.

### Task 2: App

- The `export_markdown(folder)` command, plus an "Export to folder…" button in the Sync and Export panel and in the palette.
- "Keep mirrored": the background thread re-exports 10 s after changes stop.

### Task 3: Release and community

- `.github/workflows/ci.yml` runs the tests on macOS, Windows and Ubuntu.
- `release.yml` uses tauri-action to build the unsigned `.dmg`, `.msi`/`.exe`, AppImage and `.deb`, plus a `waymark-mcp` binary per OS, on each `v*` tag.
- A Homebrew cask template.
- README (what it is, install including the Gatekeeper and SmartScreen bypass, MCP setup, sync, privacy), CONTRIBUTING.md, docs/architecture.md, and issue templates.
