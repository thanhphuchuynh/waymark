# Waymark Plan 4: MCP server

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** A coding agent (Claude Code, Codex…) runs `waymark-mcp` and can search, read, create and update notes. Its writes merge and sync like any other edit, and the app marks agent-edited notes with an amber dot.

**Architecture:**
- **Shared tool logic:** `crates/core/src/tools.rs` holds the tool definitions and one `call(&mut Vault, name, args) -> Result<String>`, used by both processes.
- **The binary:** `crates/mcp` is a hand-rolled MCP stdio server (newline-delimited JSON-RPC 2.0) that handles `initialize`, `tools/list`, `tools/call` and `ping`.
- **App running:** the app listens on 127.0.0.1 on a random port. It writes `<data>/app-endpoint.json` (port plus a random token, mode 600), and the MCP binary forwards tool calls there, so only one process ever writes the vault.
- **App closed:** the MCP binary opens the vault itself while holding `<data>/vault.lock`. The app holds the same lock for its lifetime.

**Spec:** docs/superpowers/specs/2026-12-18-waymark-design.md, sections MCP server and Visual direction (agent dot).

## Review Focus

1. **Two processes writing the same data dir:** never at the same time. The lock and the forwarding to the app are tested. Tasks 3 and 4.
2. **Bad tool arguments** (an unknown id, a missing field, a bad status): an MCP tool error (`isError`), never a crash of the server. Task 1.
3. **A local connection without the token:** refused. Task 3.
4. **A stale endpoint file after the app crashed:** the MCP binary falls back to opening the vault itself. Task 4.
5. **An agent replacing a body the user is editing:** merged by diff (`LoroText::update`), not a wholesale overwrite. Task 1.

### Task 1: Core tools

- The seven tools: `search_notes`, `read_note`, `create_note`, `update_note` (title, body, append, tags, notebook path), `list_notebooks`, `list_tags` and `set_status`.
- Notes are marked `agent` in their meta. A user's own edit clears the mark.
- Tests run in `crates/core/tests/tools.rs`.

### Task 2: The `waymark-mcp` stdio protocol

- Integration test: spawn the binary with a temporary `--data-dir`, then send initialize, tools/list, tools/call create and tools/call search.

### Task 3: The app's agent endpoint and the vault lock

- The app serves `tools::call` over a token-checked line protocol on loopback.
- The vault is opened under `vault.lock`.
- Tests: a call with the right token creates a note in the app's vault; a wrong token is refused.

### Task 4: The binary routes to the app when it is running

- Test: with a live endpoint, the binary's write lands in the app's in-memory vault. With a stale endpoint, it falls back to opening the vault directly.

### Task 5: Agent dot in the tree, and setup docs

- The tree shows an amber dot when `meta.agent` is set.
- The README gets a `claude mcp add waymark -- waymark-mcp` snippet.
