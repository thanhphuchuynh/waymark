# Layout, Tab, Vim, Shortcuts and Settings Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Resizable and hideable panels, a working Tab key, Vim `:` commands and help, a ⌘/ shortcut list, and a ⌘, Settings panel backed by `settings.json`.

**Architecture:** Rust owns `settings.json` (two commands, normalised and crash-safe); the UI keeps one settings signal and applies it. One shortcut table drives the key handler, the palette, the ⌘/ panel and the macOS menu. Layout maths is a pure function; the drag handle is one small component.

**Tech Stack:** Tauri 2, SolidJS, CodeMirror 6 (`@codemirror/commands`, `@replit/codemirror-vim`), Vitest + jsdom, Rust tests via `tauri::test`.

**Spec:** `docs/superpowers/specs/2026-12-19-layout-settings-design.md`

## Global Constraints

- No new UI libraries. `@codemirror/commands` 6.11.2 is already installed as a dependency of `codemirror`; add it to `app/package.json` as a direct dependency (same version) so it can be imported.
- Works at the minimum window size 900×600; jsdom's default `innerWidth` is 1024.
- Every new control is keyboard-reachable and has an accessible name.
- Settings stay per computer: `settings.json` sits in the data dir beside `export.json` (respects `WAYMARK_DATA_DIR`), never in the vault.
- Defaults: fontSize 13 (11–20), lineWidth "wide" (`narrow` 72ch / `wide` 100ch / `full`), tabSize 2 (2|4), useSpaces true, lineNumbers false, spellCheck false, vim false, accent "amber" (amber #f2a93b, teal #5fc4a6, blue #7aa7ff, coral #e07a5f), sidebarWidth 260 (180–480), infoWidth 232 (180–400), split 0.5, sidebarHidden false, infoHidden false; each editor pane ≥ 320 px; rail is 44 px.
- macOS shows ⌘/⌥, Windows and Linux show Ctrl/Alt.
- Commits end with the Co-Authored-By / Claude-Session lines used on this repo.
- Full check before finishing: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `pnpm test`, `pnpm build` (in `app/`).

## Review Focus

1. **A hand-edited `settings.json` with wrong types** (`"fontSize": "big"`, `"split": 7`, `"layout": []`): the app starts, each bad value falls back on its own, other values survive. → Task 1 test `bad_values_fall_back_one_by_one`.
2. **Vim on, Ctrl keys on Windows/Linux**: Ctrl-W in the editor deletes a word in insert mode and never closes the tab. → Task 3 test `with Vim on, Ctrl keys Vim uses stay in the editor off macOS`.
3. **Esc then Tab with Vim on** leaves the editor (Tab not prevented). → Task 5 test `Esc then Tab is never captured, with Vim on or off`.
4. **Stored widths that no longer fit** (big sidebar, then a 900 px window with the split open): panels shrink, then the info panel hides, then the sidebar; nothing goes below its minimum or negative. → Task 4 test `fitLayout shrinks, then hides info, then sidebar`.
5. **Old Vim choice** in `localStorage['waymark.vim'] === '1'` survives the move to `settings.json` and the old key is removed. → Task 2 test `the old Vim choice moves into settings once`.

---

### Task 1: `settings.json` in Rust, plus agent status

**Files:**
- Create: `app/src-tauri/src/settings.rs`
- Modify: `app/src-tauri/src/lib.rs` (module, `app.manage(settings::SettingsCtl::load(&dir))`, `app.manage(AgentRunning(bool))` from the `agent::serve` result, register commands)
- Test: `app/src-tauri/tests/ipc.rs`

**Interfaces:**
- Produces commands (camelCase JSON):
  - `settings_get() -> { settings: Settings, notice: string | null }` — `notice` is set once if the file was broken and renamed.
  - `settings_set(patch: object) -> Settings` — deep-merges `patch` into the current settings, normalises, writes, returns the result.
  - `agent_status() -> { running: bool }`.
- `Settings` JSON shape exactly as the spec's `settings.json` block (`version`, `editor`, `appearance`, `layout`).

- [ ] **Step 1: Write the failing tests** in `ipc.rs`:
  - `settings_start_at_defaults_and_persist`: fresh dir → `settings_get` equals the defaults from Global Constraints with `notice: null`; `settings_set({"editor":{"fontSize":15}})` returns fontSize 15 and the rest unchanged; a second `app(dir)` reads 15 back; `settings.json` exists in the dir.
  - `bad_values_fall_back_one_by_one`: write `{"version":1,"editor":{"fontSize":"big","tabSize":4,"vim":true},"layout":{"split":7,"sidebarWidth":9000},"appearance":{"accent":"pink"},"extra":{"keep":1}}` → `fontSize` 13, `tabSize` 4, `vim` true, `split` 0.5, `sidebarWidth` 480 (clamped), `accent` "amber"; after any `settings_set` the file still contains `"extra":{"keep":1}`.
  - `a_broken_settings_file_is_set_aside`: write `{not json` → `settings_get` returns defaults and a notice mentioning `settings.json.broken`; that file exists with the old bytes; a second `settings_get` returns `notice: null`.
  - `agent_status_reports_the_endpoint`: `agent_status` → `{"running": true}` in the test app.
- [ ] **Step 2: Run** `cargo test -p waymark-app --test ipc settings agent_status` — Expected: FAIL (unknown command).
- [ ] **Step 3: Implement** `SettingsCtl { file, value: Mutex<serde_json::Value>, notice: Mutex<Option<String>> }` with `load(dir)`, `normalise(Value) -> Value` (per-key type check, clamp numeric ranges, enum check, unknown keys kept) and atomic write (temp + rename, as `write_vault_json`). Work on `serde_json::Value` so unknown keys survive; no typed struct needed.
- [ ] **Step 4: Run** the four tests, then `cargo test -p waymark-app` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(app): settings.json with per-value fallbacks, agent status command`.

### Task 2: Settings store in the UI

**Files:**
- Create: `app/src/lib/settings.ts`, `app/src/lib/settings.test.ts`
- Modify: `app/src/api.ts`, `app/src/test/fakeVault.ts` (in-memory `settings_get`/`settings_set`/`agent_status`, deep merge, no validation), `app/src/App.tsx` (load on mount, show `notice` in the existing error banner)

**Interfaces:**
- Consumes: Task 1 commands.
- Produces:
  - `type Settings = { version: 1; editor: {...}; appearance: { accent: Accent }; layout: Layout }`, `type Accent = 'amber'|'teal'|'blue'|'coral'`, `type Layout = { sidebarWidth: number; infoWidth: number; split: number; sidebarHidden: boolean; infoHidden: boolean }`.
  - `DEFAULTS: Settings`, `ACCENTS: Record<Accent, string>`.
  - `settings(): Settings` (Solid signal, starts at `DEFAULTS`).
  - `loadSettings(): Promise<string | null>` — fetches, migrates the old Vim key, applies the accent CSS variable, returns the notice.
  - `updateSettings(patch: DeepPartial<Settings>): Promise<void>` — updates the signal immediately, then `api.settingsSet`.
  - `api.settingsGet()`, `api.settingsSet(patch)`, `api.agentStatus()`.

- [ ] **Step 1: Write failing tests** in `settings.test.ts` (with `installFakeVault()`):
  - `the old Vim choice moves into settings once`: `localStorage['waymark.vim']='1'` → after `loadSettings()`, `settings().editor.vim === true`, the fake's stored settings have `vim: true`, and `localStorage.getItem('waymark.vim') === null`.
  - `updates show at once and are saved`: `updateSettings({ editor: { fontSize: 16 } })` → `settings().editor.fontSize === 16` synchronously, and the fake has 16 after awaiting.
  - `the accent colour is applied to the page`: `updateSettings({ appearance: { accent: 'teal' } })` → `document.documentElement.style.getPropertyValue('--accent') === '#5fc4a6'`.
- [ ] **Step 2: Run** `pnpm exec vitest run src/lib/settings.test.ts` — Expected: FAIL (module missing).
- [ ] **Step 3: Implement** `settings.ts` and the api functions; in `App.tsx` call `loadSettings()` on mount and route a non-null notice to `setError`.
- [ ] **Step 4: Run** `pnpm test` — Expected: PASS (all existing tests too).
- [ ] **Step 5: Commit** `feat(ui): settings store with Vim migration and accent colour`.

### Task 3: One shortcut table

**Files:**
- Create: `app/src/lib/shortcuts.ts`, `app/src/lib/shortcuts.test.ts`
- Modify: `app/src/App.tsx` (replace `onKey` with the table; build palette commands from it; add actions for the new shortcuts)

**Interfaces:**
- Produces:
  - `type ShortcutId = 'palette'|'newNote'|'closeTab'|'split'|'toggleSidebar'|'toggleInfo'|'settings'|'shortcuts'|'save'|'prevTab'|'nextTab'|'focusPane1'|'focusPane2'|'togglePreview'`.
  - `interface Shortcut { id?: ShortcutId; keys: string[]; label: string; group: 'General'|'Notes'|'Panes and layout'|'Editor'|'Vim'; vimKey?: boolean; menu?: boolean }` — `keys` in CodeMirror notation (`'Mod-k'`, `'Mod-Alt-i'`, `'Mod-\\'`, `'Mod-['`); entries without `id` are display-only (Tab, Esc-then-Tab, CodeMirror's ⌘F/⌘D/⌥-click/⌘Z).
  - `SHORTCUTS: Shortcut[]` — the spec's table. `vimKey: true` on: newNote (Ctrl-N), closeTab (Ctrl-W), toggleSidebar (Ctrl-B), togglePreview (Ctrl-E), palette (its Ctrl-P key), prevTab (Ctrl-[), toggleInfo (Ctrl-Alt-I). `menu: true` on toggleSidebar, toggleInfo, split, togglePreview, settings, shortcuts.
  - `isMac(): boolean` (from `navigator.platform`/`userAgent`; tests stub it via `setPlatformForTests(mac: boolean)`).
  - `formatKeys(keys: string, mac = isMac()): string` → `'⌥⌘I'` / `'Ctrl+Alt+I'`.
  - `matchShortcut(e: KeyboardEvent, ctx: { vimOn: boolean; inEditor: boolean; mac?: boolean }): ShortcutId | null` — null when the matched key is a Vim key and `vimOn && inEditor && !mac`; on mac returns null for `menu: true` ids (the native menu handles them, Task 9).
- App actions: `prevTab`/`nextTab` cycle the focused pane's tabs; `focusPane1/2` set focus (and focus that pane's editor if open); `save` calls `saves.flushAll()`; `togglePreview` dispatches `waymark:toggle-preview` with `{ paneId }` (EditorPane listens and flips its mode); `settings`/`shortcuts`/`toggleSidebar`/`toggleInfo` come from Tasks 4, 7, 8 — wire them to signals now (`settingsOpen`, `shortcutsOpen`, `updateSettings({layout:{...Hidden}})`).

- [ ] **Step 1: Write failing tests** in `shortcuts.test.ts`:
  - `formatKeys shows symbols on macOS and words elsewhere`: `formatKeys('Mod-Alt-i', true) === '⌥⌘I'`, `formatKeys('Mod-Alt-i', false) === 'Ctrl+Alt+I'`, `formatKeys('Mod-\\', true) === '⌘\\'`.
  - `with Vim on, Ctrl keys Vim uses stay in the editor off macOS`: Ctrl-W keydown, `{vimOn:true, inEditor:true, mac:false}` → null; same with `inEditor:false` → `'closeTab'`; Ctrl-K with Vim on in editor → `'palette'`.
  - `on macOS the menu owns its shortcuts`: ⌘B with `mac:true` → null; ⌘N → `'newNote'`.
  - `every action shortcut has a unique key`: no two entries with `id` share a key string.
- [ ] **Step 2: Run** `pnpm exec vitest run src/lib/shortcuts.test.ts` — Expected: FAIL.
- [ ] **Step 3: Implement** `shortcuts.ts`; rewrite `App.tsx` `onKey` as `const id = matchShortcut(e, { vimOn: settings().editor.vim, inEditor: !!(e.target as Element)?.closest?.('.cm-editor') }); if (id) { e.preventDefault(); actions[id]() }`; palette entries = `SHORTCUTS.filter(s => s.id)` mapped to `{ label, hint: formatKeys(keys[0]), run }` plus the existing non-shortcut entries (statuses, tags, trash, export, toggle Vim).
- [ ] **Step 4: Add an App test** `ctrl+[ and ctrl+] move between tabs, ctrl+e flips source and preview` (non-mac platform) and run `pnpm test` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): one shortcut table for keys, palette and lists`.

### Task 4: Resizable, hideable layout

**Files:**
- Create: `app/src/lib/layout.ts`, `app/src/lib/layout.test.ts`, `app/src/components/Resizer.tsx`
- Modify: `app/src/App.tsx` (apply widths, three resizers, split fraction, hide/show), `app/src/theme.css` (drop the `@media (max-width: 1180px)` rule and fixed `.sidebar`/`.info-panel` widths; add `.resizer` styles), `app/src/App.test.tsx` (`beforeEach` sets `window.innerWidth = 1400` so existing split tests keep the info panel)

**Interfaces:**
- Consumes: `settings().layout`, `updateSettings`.
- Produces:
  - `fitLayout(windowWidth: number, l: Layout, panes: 1 | 2): { sidebar: number | null; info: number | null; split: number }` — null = hidden. User-hidden panels stay null. Order: use stored widths if `44 + sidebar + info + panes*320 ≤ W`; else shrink sidebar and info toward their minimums (180) proportionally; if minimums don't fit, hide info; if still not, hide sidebar. `split` is clamped so each pane is ≥ 320 px of the space left.
  - `<Resizer label: string; value: number; min: number; max: number; side: 'left'|'right'; onChange(v): void; onCommit(v): void; onReset(): void />` — `role="separator"`, `aria-orientation="vertical"`, `aria-valuenow/min/max`, `tabIndex=0`; pointer drag computes from `clientX` deltas (`side: 'right'` means the value grows when dragging left, for the info panel); ←/→ change by 16; double-click calls `onReset`; `onCommit` fires on pointerup and after each arrow key (that's when settings are written).
- Accessible names: `"Resize sidebar"`, `"Resize panes"`, `"Resize info panel"`.

- [ ] **Step 1: Write failing tests**:
  - `layout.test.ts` `fitLayout shrinks, then hides info, then sidebar`: defaults at 1400/1 pane → 260/232; `{sidebarWidth:480, infoWidth:400}` at 1100/1 pane → both shrink, sum fits, each ≥ 180; defaults at 900/2 panes → info null, sidebar ≥ 180; at 800/2 panes → both null; `sidebarHidden:true` at 1400 → sidebar null, info 232; split 0.9 with 2 panes at 1400 → split leaves the right pane ≥ 320 px.
  - `App.test.tsx` `dragging and arrow keys resize the sidebar, double-click resets, ⌘B hides it`: pointerDown on "Resize sidebar" at clientX 300, pointerMove to 400, pointerUp → sidebar element style width `360px` and fake settings `sidebarWidth` 360; ArrowLeft → 344; dblClick → 260; Ctrl/⌘-B (per stubbed platform, non-mac so the key handler runs) → the Library navigation is gone, again → it's back.
- [ ] **Step 2: Run** `pnpm exec vitest run src/lib/layout.test.ts src/App.test.tsx` — Expected: the new tests FAIL.
- [ ] **Step 3: Implement** `layout.ts`, `Resizer.tsx`, and wire them in `App.tsx`; window width from a signal updated on `resize`. Panes get `flex-basis` from `split` (pane 1 `split*100%`, pane 2 the rest).
- [ ] **Step 4: Run** `pnpm test` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): drag, keyboard and double-click resizing; hide sidebar and info panel`.

### Task 5: Editor settings and Tab

**Files:**
- Create: `app/src/lib/editorTab.ts`, `app/src/lib/editorTab.test.ts`
- Modify: `app/src/components/EditorPane.tsx`, `app/package.json` (direct `@codemirror/commands`)

**Interfaces:**
- Consumes: `settings().editor`.
- Produces:
  - `tabKeymap(): Extension` — `Prec.high(keymap.of([{ key: 'Tab', run }, { key: 'Shift-Tab', run: outdent }]))` plus a `domEventHandlers({ keydown })` that records whether the previous key was Escape.
  - `tabRun(view): boolean` — returns false (not handled, browser moves focus) when the previous key was Escape; else `acceptCompletion(view) || indentListItem(view) || indentCode(view)`.
  - `indentListItem(view)`: on a line matching `^\s*([-*+]|\d+\.)\s(\[[ xX]\]\s)?` (or every selected line that does), add one indent unit at line start. `outdent(view)`: remove one unit (falls back to `indentLess`).
  - `indentCode(view)`: with a multi-line selection `indentMore`; else insert one indent unit (`indentUnit` from settings: tabSize spaces or `\t`).
- EditorPane: one `Compartment` for editor settings (font size via theme, `.cm-content { max-width: 72ch|100ch|none; margin: 0 auto }`, `indentUnit`, `EditorState.tabSize`, line numbers, `EditorView.contentAttributes.of({ spellcheck })`); replace `basicSetup` with the same pieces minus `lineNumbers`/`foldGutter` so line numbers can be toggled (add both back inside the compartment when `lineNumbers` is on). Vim on/off reads `settings().editor.vim`; `toggleVim` calls `updateSettings`; the `waymark.vim` localStorage read/write is deleted. Listen for `waymark:toggle-preview` (Task 3).

- [ ] **Step 1: Write failing tests** in `editorTab.test.ts` (real `EditorView` in jsdom with markdown + `tabKeymap()` + `indentUnit.of('  ')`):
  - `Tab nests a list item and Shift-Tab brings it back`: doc `- a\n- b`, cursor on line 2 → Tab → `- a\n  - b`; Shift-Tab → `- a\n- b`. Same for `- [ ] task` and `1. one`.
  - `Tab indents several selected lines in code`: select both lines of `x\ny` inside a fence → Tab → `  x\n  y`.
  - `Tab inserts the indent unit elsewhere`: plain line, cursor at start → `  ` inserted; with `indentUnit.of('\t')` → `\t`.
  - `Esc then Tab is never captured, with Vim on or off`: dispatch keydown Escape then a Tab `KeyboardEvent` on `view.contentDOM` → `defaultPrevented === false`; repeat with `vim()` in the extensions.
  - `Tab accepts an open completion`: start completion with a one-option source, Tab → option inserted.
- [ ] **Step 2: Run** `pnpm exec vitest run src/lib/editorTab.test.ts` — Expected: FAIL.
- [ ] **Step 3: Implement** `editorTab.ts` and the EditorPane changes.
- [ ] **Step 4: Add an App test** `editor settings apply to open editors`: `updateSettings({ editor: { fontSize: 17, lineNumbers: true } })` → `.cm-editor` font size 17px and a `.cm-lineNumbers` gutter exists; run `pnpm test` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(editor): Tab indents lists and code, accepts completions; editor settings`.

### Task 6: Vim `:` commands

**Files:**
- Create: `app/src/lib/vimCommands.ts`
- Modify: `app/src/components/EditorPane.tsx` (call `registerVimCommands()` once), `app/src/App.tsx` (listen for `waymark:vim`), `app/src/App.test.tsx`

**Interfaces:**
- Produces: `registerVimCommands(): void` (idempotent) using `Vim.defineEx` for `write`/`w`, `quit`/`q`, `wq`, `xit`/`x`, `split`/`sp`, `vsplit`/`vs`, `edit`/`e`. Each finds the view from `cm.cm6` and dispatches `new CustomEvent('waymark:vim', { bubbles: true, detail: { cmd: 'save'|'close'|'saveClose'|'split'|'open', arg?: string } })` on `view.dom`.
- App: `save` → `saves.flushAll()`; `close` → close the tab of the pane containing the event target; `saveClose` → both; `split` → `split()` if not split; `open` → the existing `openWikilink(arg)`, and if nothing matched, `setError(\`No note called "${arg}"\`)` (make `openWikilink` return whether it found a note).

- [ ] **Step 1: Write failing App tests** (Vim on via `updateSettings`): `vim :q closes the tab and :e opens a note by title`: create notes "Alpha" and "Beta", open Alpha, `Vim.handleEx(getCM(view), 'e Beta')` → Beta's tab is active; `'q'` → Beta's tab gone; `'e Nope'` → alert `No note called "Nope"`. `vim :w saves now`: type, `handleEx 'w'`, the fake's body updated without advancing timers.
- [ ] **Step 2: Run** `pnpm exec vitest run src/App.test.tsx` — Expected: the new tests FAIL.
- [ ] **Step 3: Implement** `vimCommands.ts` and the App listener.
- [ ] **Step 4: Run** `pnpm test` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(vim): :w :q :wq :x :sp :vs :e commands`.

### Task 7: Shortcut list (⌘/), Vim help, docs

**Files:**
- Create: `app/src/components/ShortcutsPanel.tsx`, `app/src/lib/vimHelp.ts`, `docs/vim.md`
- Modify: `app/src/App.tsx`, `README.md` (link to `docs/vim.md` and mention ⌘/), `app/src/App.test.tsx`

**Interfaces:**
- Consumes: `SHORTCUTS`, `formatKeys`, `settings().editor.vim`.
- Produces:
  - `VIM_HELP: { title: string; rows: [keys: string, what: string][] }[]` — sections Modes, Motions, Operators, Waymark commands (the Task 6 list), Not supported (no macros across notes, no `.vimrc`, system clipboard only through `"+`), Leaving the editor (Esc then Tab).
  - `<ShortcutsList />` — grouped table of SHORTCUTS with `formatKeys`, plus a Vim section from `VIM_HELP`; when Vim is on and not macOS, `vimKey` entries show `"outside the editor, or via ⌘K"` (with Ctrl+K on non-mac). Exported for reuse in Settings › Keyboard.
  - `<ShortcutsPanel onClose />` — `role="dialog"` `aria-label="Keyboard shortcuts"` wrapping `<ShortcutsList />`, closes on Esc and backdrop click.
- `docs/vim.md`: the same content as `VIM_HELP` in prose and tables, plus how to turn Vim on (Settings › Editor or the status bar).

- [ ] **Step 1: Write a failing App test** `⌘/ lists every shortcut for this platform`: non-mac platform, Ctrl-/ → dialog "Keyboard shortcuts" contains `Ctrl+B` next to "Show / hide sidebar" and `Ctrl+Alt+I`; with Vim on, the "Close tab" row says "outside the editor"; Esc closes it. And `every shortcut with an action is in the list` (loop over `SHORTCUTS`).
- [ ] **Step 2: Run** — Expected: FAIL.
- [ ] **Step 3: Implement** the components, `vimHelp.ts` and `docs/vim.md`.
- [ ] **Step 4: Run** `pnpm test` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): keyboard shortcut list, Vim help and docs/vim.md`.

### Task 8: Settings panel (⌘,)

**Files:**
- Create: `app/src/components/SettingsPanel.tsx`, `app/src/components/SettingsPanel.test.tsx`
- Modify: `app/src/components/SyncPanel.tsx` → split into `SyncSection` and `ExportSection` (same content, no dialog frame or close button; the recovery-key step must still block closing Settings: `SyncSection` takes `onBlockClose(blocked: boolean)`), `app/src/components/SyncPanel.test.tsx` (render `<SettingsPanel section="sync" onClose />`, same assertions; the export test uses `section="export"`), `app/src/App.tsx` (rail button "Settings" opens `section="sync"` from the sync status and rail Sync button; ⌘, opens the last section, default "editor"; palette entries "Settings", "Sync settings", "Export to Markdown…")

**Interfaces:**
- Consumes: `settings`, `updateSettings`, `ShortcutsList`, `api.agentStatus`, `getVersion()` from `@tauri-apps/api/app` (fake answers `plugin:app|version` with `"0.1.0"`).
- Produces: `<SettingsPanel section?: Section; onClose(): void />`, `type Section = 'editor'|'appearance'|'keyboard'|'sync'|'agents'|'export'|'about'`. `role="dialog"` `aria-label="Settings"`; section list is a `nav` of buttons with `aria-current`; controls are labelled inputs (`Font size` number 11–20, `Line width` select, `Tab size` select 2/4, `Use spaces`, `Line numbers`, `Spell check`, `Vim` checkboxes; `Accent colour` radio group with the four names; "A light theme is planned."). Agents: "Agent connection: running/not running", a read-only field with `claude mcp add waymark -- waymark-mcp` and a Copy button (`navigator.clipboard.writeText`), and a JSON block `{"mcpServers":{"waymark":{"command":"waymark-mcp"}}}` with its own Copy button. About: version, "MIT OR Apache-2.0", links to the docs and repo opened with the existing opener approach (if none exists, plain text URLs).

- [ ] **Step 1: Write failing tests** in `SettingsPanel.test.tsx`:
  - `changing editor settings applies at once and is saved`: set Font size 16, tick Line numbers → `settings().editor` updated and the fake holds them.
  - `accent colour changes the page colour`: pick Teal → `--accent` is `#5fc4a6`.
  - `agents section shows the connection and copies the command`: running → "running"; Copy → clipboard stub received the command.
  - `keyboard section shows the shortcut list`: contains "Show / hide sidebar".
  - Existing SyncPanel tests pass against the new frame (recovery key still blocks closing).
- [ ] **Step 2: Run** `pnpm exec vitest run src/components` — Expected: FAIL.
- [ ] **Step 3: Implement** `SettingsPanel.tsx`, the SyncPanel split and the App wiring.
- [ ] **Step 4: Run** `pnpm test` and `pnpm build` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): Settings panel with editor, appearance, keyboard, sync, agents, export, about`.

### Task 9: macOS menu bar

**Files:**
- Create: `app/src-tauri/src/menu.rs`
- Modify: `app/src-tauri/src/lib.rs` (on macOS only: `.menu(menu::build)` and `.on_menu_event` emitting `waymark://menu` with the item id), `app/src/App.tsx` (listen for `waymark://menu`, run `actions[id]`), `app/src/lib/shortcuts.test.ts`

**Interfaces:**
- Produces: `pub const MENU_ACTIONS: &[(&str, &str, &str)]` — (id, label, accelerator): `("settings","Settings…","Cmd+,")`, `("toggleSidebar","Show / Hide Sidebar","Cmd+B")`, `("toggleInfo","Show / Hide Info Panel","Alt+Cmd+I")`, `("split","Split / Unsplit","Cmd+\\")`, `("togglePreview","Source / Preview","Cmd+E")`, `("shortcuts","Keyboard Shortcuts","Cmd+/")`. `pub fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>>`: App submenu (about, settings, separator, hide, hide others, quit — predefined items), Edit submenu (undo, redo, cut, copy, paste, select all — predefined), View (sidebar, info, split, source/preview), Help (Keyboard Shortcuts, "Vim help" → id `vimHelp` opens the shortcuts panel scrolled to Vim, "Waymark docs" → opens the repo docs URL).
- The ids in `MENU_ACTIONS` are exactly the `menu: true` ids of `SHORTCUTS`.

- [ ] **Step 1: Write failing tests**: Rust unit test in `menu.rs` `menu_ids_match_the_shortcut_table` asserting the id list equals `["settings","toggleSidebar","toggleInfo","split","togglePreview","shortcuts"]`; TS test in `shortcuts.test.ts` `menu shortcuts match the native menu` asserting `SHORTCUTS.filter(s => s.menu).map(s => s.id)` sorted equals the same list sorted; App test `a menu event runs the same action as its shortcut` — emit `waymark://menu` with `"toggleSidebar"` through the Tauri event mock → Library navigation hides.
- [ ] **Step 2: Run** `cargo test -p waymark-app menu` and `pnpm exec vitest run src/lib/shortcuts.test.ts` — Expected: FAIL.
- [ ] **Step 3: Implement** `menu.rs` (gated `#[cfg(target_os = "macos")]` where it attaches; the const and test build everywhere) and the UI listener.
- [ ] **Step 4: Run** the full check from Global Constraints, then build and open the release app on a throwaway `WAYMARK_DATA_DIR` and confirm the View menu toggles the sidebar and copy/paste still work in the editor.
- [ ] **Step 5: Commit** `feat(app): macOS menu with View and Help, sharing the shortcut table`.
