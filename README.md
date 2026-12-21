<p align="center"><img src="app/src-tauri/icons/128x128@2x.png" width="96" alt="Waymark icon: three stacked stones"></p>

# Waymark

Markdown notes for developers. Plain Markdown, nested notebooks, tags and statuses, fast search, and an MCP server so coding agents like Claude Code can read and write your notes. Local-first, with end-to-end encrypted sync through a folder you already sync (iCloud Drive, Dropbox, Syncthing). There's no server to run and no account to create.

**Status: alpha.** Desktop only (macOS, Windows, Linux). Mobile comes later.

## Features

- **Editor:** CodeMirror 6 with Markdown highlighting, live preview, Vim mode, `[[note links]]`, and split panes with tabs.
- **Organising:** nested notebooks, tags, statuses (Active / On hold / Completed / Dropped), pins and Trash.
- **Search:** `tag:ops status:active book:Work "exact phrase" -draft`, plus a ⌘K / Ctrl+K palette.
- **Images:** paste or drop screenshots. They're stored locally and synced encrypted.
- **Sync:** choose a folder that another app already syncs between your computers. Waymark writes only encrypted files there (XChaCha20-Poly1305, key from your passphrase via Argon2id). Edits from different computers merge automatically (CRDTs, via [Loro](https://loro.dev)). If you lose both your passphrase and your recovery key, your synced notes can't be decrypted, by anyone.
- **Agents:** the `waymark-mcp` server gives agents seven tools: search, read, create, update, set status, list notebooks, list tags. Notes an agent changed get an amber dot.
- **Export:** every note as a `.md` file with YAML frontmatter, in notebook folders. You can export once or keep a folder mirrored. Export is one-way.

## Install

Builds are **not code-signed yet**. Signing costs money every year, and we'll add it once sponsors cover it. Until then:

- **macOS (Homebrew):** `brew install --cask waymark-notes/tap/waymark` handles everything.
- **macOS (`.dmg` from [Releases](https://github.com/waymark-notes/waymark/releases)):** after dragging Waymark to Applications, right-click it, choose **Open**, then **Open** again. You only need to do this once. If macOS says the app "is damaged", run `xattr -dr com.apple.quarantine /Applications/Waymark.app`.
- **macOS app:** on a Mac, Waymark is a native app (SwiftUI, macOS 15 or newer). Because it isn't signed, macOS may ask once after each update before Waymark can read its saved sync passphrase from the Keychain: choose **Always Allow**.
- **Windows and Linux** use the cross-platform Tauri app.
- **Windows (`.msi` or `.exe`):** if SmartScreen appears, click **More info**, then **Run anyway**.
- **Linux:** use the AppImage (`chmod +x` it) or the `.deb`.

## Use it from Claude Code (or any MCP client)

Download `waymark-mcp` for your OS from the same release and put it on your `PATH`. Then:

```sh
claude mcp add waymark -- waymark-mcp
```

While the Waymark app is running, agent edits go through it and appear live. When it's closed, `waymark-mcp` opens your notes directly. Use `--data-dir <folder>` (or `WAYMARK_DATA_DIR`) to point it at a different vault.

## Where your data lives

| What | Where |
|------|-------|
| Notes, search index, images | macOS `~/Library/Application Support/app.waymark.desktop/vault`, Windows `%APPDATA%\app.waymark.desktop\vault`, Linux `~/.local/share/app.waymark.desktop/vault` |
| Sync passphrase-derived key | your OS keychain (only once sync is set up) |
| Sync folder | wherever you chose; it holds only encrypted files |

## Develop

You need Rust (stable), Node 22+, pnpm 9, and on Linux the [Tauri system libraries](https://v2.tauri.app/start/prerequisites/).

```sh
cd app && pnpm install && pnpm tauri dev   # run the app
cargo test --workspace                      # Rust tests
cd app && pnpm test                         # UI tests
```

Start with [CONTRIBUTING.md](CONTRIBUTING.md) and [docs/architecture.md](docs/architecture.md).

### Building the Mac app's core

The native Mac app (in progress, `apple/`) reaches the Rust core through UniFFI.
`apple/scripts/build-core.sh` builds `crates/ffi` into `apple/build/WaymarkCore.xcframework`
and generates the Swift bindings; then `swift test --package-path apple/WaymarkKit` runs the
Swift tests. Add `--universal` for an Intel + Apple Silicon build (needs
`rustup target add x86_64-apple-darwin`).

To build and run the Mac app itself (needs Xcode and `brew install xcodegen`):

```sh
xcodegen --spec apple/project.yml
xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark -derivedDataPath apple/build/dd build
open apple/build/dd/Build/Products/Debug/Waymark.app --args --data-dir /tmp/waymark-try
```

Leave out `--args --data-dir …` to open the same notes as the Tauri app (only one of the two can have them open at a time).

## License

Licensed under either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
