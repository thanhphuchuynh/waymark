# Layout, Tab, Vim, Shortcuts and Settings Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** In the Windows and Linux app, panels can be resized and hidden, Tab indents, Vim has `:` commands and a help page, every shortcut is in one list (Ctrl+/) with the right key names, and one Settings panel (Ctrl+,) holds what is now spread over dialogs and web-view storage.

**Architecture:** Rust owns `settings.json` (two commands); the UI keeps one settings signal, shows a change at once and sends it on. One shortcut table drives the key handler, the palette's hints, every label and the list. Layout maths is a pure function, and the handle is one small component. The Sync, Privacy and export controls lose their dialog frames and become sections of Settings.

**Tech Stack:** Tauri 2, SolidJS, CodeMirror 6, `@replit/codemirror-vim`, Vitest with jsdom, Rust tests through `tauri::test`. No new dependency.

**Spec:** `docs/superpowers/specs/2026-12-19-layout-settings-design.md`, corrected together with this plan, and `docs/superpowers/specs/2026-12-22-shared-rules.md` (§6), which wins where they differ. Mockups, read only: `docs/design/waymark/Layout.dc.html`, `Settings.dc.html`, and `MacSettings.html` for wording.

**Replaces** `2026-12-19-layout-settings-plan.md` (in git history). It was written before reminders, locked notes, Personal, links, templates and tables. Ctrl+Shift+R, Ctrl+Shift+D and Ctrl+Shift+Alt+D have been taken since; none clashes with a key added here.

**Relies on three branches being in `main`**, and `main` in this branch, before Task 1:
- `backlinks-tauri`: `LinksSection` in the info panel's Outline tab, `HistoryDialog`.
- `templates-tauri-ui`: the Templates group and daily template picker in `Sidebar.tsx`, `openMade`, and `onKey` with its one dialog check.
- `tables-tauri-edit`: `lib/tables.ts` (`tableEditing`), the palette's table commands, and `@codemirror/commands` in `package.json`.

If a name there changed in the merge, use the merged one.

## Which tasks run at the same time

`App.tsx` is the file every feature meets in. Only the tasks marked **App** touch it and `App.test.tsx`, and they run one after another. Tasks in one row share no file, so each can have its own worktree. Merge a row before starting the next.

| Row | Tasks | Files they own |
|---|---|---|
| A | **1** settings file (Rust) · **2 App** settings in the UI | 1: `crates/runtime`, `app/src-tauri`. 2: `api.ts`, `fakeVault.ts`, `lib/settings.ts`, `index.tsx`, `EditorPane.tsx`, `Preview.tsx` |
| B | **3 App** shortcut table · **4** editor and Tab · **5** layout maths and handle · **6** Settings sections | 3: `lib/shortcuts.ts`, `Palette`, `Sidebar`, `InfoPanel`. 4: `EditorPane.tsx`, `lib/editorKeys.ts`. 5: `lib/layout.ts`, `Resizer.tsx`, `theme.css`. 6: `SettingsPanel`, `SyncPanel`, `PrivacyPanel` |
| C | **7 App** layout in the window · **8** shortcut list and Vim help | 7: `lib/shortcuts.ts`, `theme.css`. 8: `ShortcutsPanel`, `lib/vimHelp.ts`, `SettingsPanel`, `docs/vim.md` |
| D | **9 App** Vim commands | `lib/vimCommands.ts`, `EditorPane.tsx` |
| E | **10 App** Settings and the list in the window | `lib/shortcuts.ts`, `Sidebar`, `SettingsPanel`, `SyncPanel`, `PrivacyPanel` |
| F | **11** docs and the whole check | `README.md`, the design |

## Rulings

Decisions made without asking, each with what it costs. Task 11 adds any made during the build.

**Scope**

1. **No macOS menu bar.** The Mac has its own app and releases don't ship this one there. The small default menu with Quit stays. *Cost:* someone who runs this app on a Mac has no View or Help menu; the keys and the palette do all of it.
2. **Settings groups follow shared rules §6:** General, Editor, Sync, Agents and Export as on the Mac, plus Keyboard and About, which the Mac has in its Help and app menus. The design's Appearance is General, which also gets the lock password and the daily note template. *Cost:* the mockup's section name changes.
3. **The Privacy dialog goes.** Its lock password part becomes Settings › General and its agents switch Settings › Agents, as on the Mac. The rail's Privacy button and Lock Note without a password open General. *Cost:* two places instead of one dialog.
4. **The daily template picker moves** from the sidebar to Settings › General. Its old place was there because this app had no Settings (templates plan, ruling 27). *Cost:* one more click.
5. **No count of connected agents.** Each call is its own connection, so nobody knows the number. *Cost:* the panel only says whether the connection runs.
6. **About shows addresses as text with Copy.** This app has no way to open a browser, and adding one is a new plugin and permission. *Cost:* paste instead of click.
7. **Spell check is off on Linux.** WebKitGTK starts with it off, and neither Tauri nor wry turns it on. The switch is disabled there with a line that says so. *Cost:* none on Windows; Linux waits for a `webkit2gtk` call someone can test.
8. `waymark.mode.*`, `waymark.expanded`, `waymark.sort` and `waymark.groupDue` stay in web-view storage: they are where you left off, not settings. *Cost:* clearing the web view's data still resets them.

**The settings file**

9. **A value that isn't allowed becomes its default**, also when it is only out of range (`fontSize: 24` is 13, not 20): the design's "one by one", without a second rule. *Cost:* a wrong guess by hand isn't pulled to the nearest limit.
10. **Each write reads the file again and changes only its own keys.** So a hand edit made while Waymark is open survives, and so would a second window's. There is one window, a second start hands over to the first, and the vault lock stops anything else: no two processes write the file. *Cost:* the hand edit shows at the next start.

**Keys**

11. **Ctrl and ⌘ both count on every system, as today; only labels look at the system.** The Vim rule asks whether Ctrl was pressed, not which system it is. *Cost:* on a Mac, Ctrl+B or Ctrl+E in the editor runs our command and doesn't move the caret.
12. **Our keys come before CodeMirror's.** Today both act on one press, because the window hears it after the editor. The listener moves to the capture phase. *Cost:* in the editor, Ctrl+[ and Ctrl+] no longer indent (Tab does) and Ctrl+/ no longer comments a line.
13. **Modifiers must match exactly, and AltGr is never a shortcut:** on many layouts it types letters and `[`, `]`, `\`. *Cost:* Ctrl+Shift+N stops making a note, and where a web view reports Ctrl+Alt as AltGr, the info panel and Due Date are only in the palette.
14. **Unsplit keeps the right pane's tabs** by adding them to the left one. *Cost:* close the ones you don't want.

**Tab**

15. **A list item goes under the one above it:** the indent is that item's marker width, or the tab size if that is more, so `1.` gets 3 spaces. The Mac adds 2, which Markdown doesn't read as nested under `1.`. *Cost:* the two apps differ for numbered lists until the Mac follows.
16. **An Esc that closes the completion list doesn't count for "Esc, then Tab".** Otherwise dismissing `[[` in a table cell and pressing Tab would leave the note. *Cost:* one more Esc.
17. **Line width is for the editor only, and text stays on the left,** in line with the title and toolbar. *Cost:* the preview keeps its own width.

**Layout**

18. **The panel you ask for wins.** When there isn't room, the info panel goes first, unless you just asked for it: then the sidebar goes. Without this, Ctrl+Alt+I and Due Date would do nothing in a 900 px window with two panes. *Cost:* one bit of state, not saved.
19. **Whatever needs a hidden panel shows it:** a rail button or "Show Tags" the sidebar, Due Date the info panel. *Cost:* a panel you hid comes back, and stays until you hide it.
20. **Enter on a handle resets it,** the keyboard's double-click. *Cost:* none; Enter does nothing else there.
21. **A hidden panel is taken out of the page,** so a hidden Outline doesn't search the vault for mentions after each change. *Cost:* the sidebar forgets its scroll position and a half-typed notebook name.

## Global Constraints

- Windows and Linux are the clients. The app still builds and passes its tests on a Mac.
- Works at 900×600. Every control works without a mouse and has a name for screen readers.
- `settings.json` holds only what belongs to this computer and sits beside `export.json` in the data folder. The daily note template, "Let agents see Personal notes", notebooks and tag colours stay in the workspace document.
- Defaults and limits: `fontSize` 13 (whole, 11–20) · `lineWidth` `wide` (`narrow` 72ch, `wide` 100ch, `full`) · `tabSize` 2 (2 or 4) · `useSpaces` true · `lineNumbers` false · `spellCheck` false · `vim` false · `accent` `amber` (`amber` #f2a93b, `teal` #5fc4a6, `blue` #7aa7ff, `coral` #e07a5f) · `sidebarWidth` 260 (180–480) · `infoWidth` 232 (180–400) · `split` 0.5 (between 0 and 1) · `sidebarHidden` false · `infoHidden` false. A pane is at least 320 px, the rail is 44 px.
- Keys are written `Mod-Shift-Alt-x` in code; `Ctrl+Shift+Alt+D` on Windows and Linux; `⇧⌥⌘D` on a Mac.
- One dialog check: while a dialog is open, a key from the table does nothing, and neither the editor nor the web view gets it.
- Exact copy:
  - Sections: "General", "Editor", "Keyboard", "Sync", "Agents", "Export", "About". Under the list: "Saved on this computer in settings.json".
  - General: "Accent colour", "A light theme is planned.", "Locked Notes", "Daily note template", "Used by Today's Note. It follows you to your other devices."
  - Editor: "Font size", "Line width" (Narrow, Wide, Full), "Tab size", "Use spaces", "Line numbers", "Check spelling while typing", "Vim mode" with "Esc then Tab still leaves the editor. See Keyboard for Vim help."
  - Agents: "Let agents see Personal notes" with "Synced to your devices. Locked notes stay hidden either way."; "Agents can reach Waymark while it's open. When it's closed, they open your notes directly." or "The agent connection couldn't start. Restart Waymark to try again."; "Connect Claude Code"; "Any MCP client"; "Copy".
  - Notices: "Waymark couldn't read settings.json, so it uses the default settings. Your file is kept as settings.json.broken." and "Couldn't save your settings: <why>. They last until you close Waymark."
  - Status bar: `No note called “<title>”`.
- Tests use `installFakeVault()` or a temporary data folder. jsdom's `navigator.platform` is empty on every system, so labels in tests say Ctrl unless a test stubs it.
- CodeMirror reads `keyCode`: a test that sends Tab or Esc to `view.contentDOM` sets 9 or 27.
- `docs/design/` is read only.
- Before each commit: `cd app && pnpm test && pnpm build`; for Rust also `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`.
- Commit trailers on every commit:
  ```
  Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>
  Claude-Session: https://claude.ai/code/session_016bGCFFdcqrCvn6udKqpBR6
  ```

## Review Focus

1. **A damaged or hand-edited `settings.json`:** wrong types, half a file, a byte-order mark from Notepad, an edit made while Waymark is open. The app starts, good values survive, nothing is overwritten unseen. Task 1.
2. **Vim on, in the editor, on Windows or Linux:** Ctrl+W deletes a word and never closes the tab; Ctrl+P while inserting doesn't open the web view's print window; Esc then Tab gets out. Vim takes Esc before CodeMirror sees it, so CodeMirror's own way out doesn't work there today. Tasks 3 and 4.
3. **A recovery key on screen while Settings can close or change section:** Esc, ×, the backdrop and the section list all wait until it is confirmed. Task 6.
4. **900×600 with two panes:** nothing gets narrower than its minimum, and every panel can still be brought back. Tasks 5 and 7.
5. **Ctrl+, pressed while typing:** what is typed next goes to Settings and not into the note, and closing gives the editor its focus back. Task 10.

---

### Task 1: `settings.json` in Rust

**Files:**
- Create: `app/src-tauri/src/settings.rs`
- Modify: `app/src-tauri/src/lib.rs` (manage `SettingsCtl` right after `Runtime::open`, which holds the vault lock; register the commands), `crates/runtime/src/lib.rs` (`agent_running`)
- Test: `app/src-tauri/tests/ipc.rs`, `crates/runtime/tests/runtime.rs`

**Interfaces:**
- Produces, as commands:
  - `settings_get() -> { settings, notice: string | null }`; the notice is given once.
  - `settings_set(patch: object) -> string | null`: the notice if a broken file was set aside first; an error if the file couldn't be written.
  - `agent_status() -> { running: bool }`, from `Runtime::agent_running(&self) -> bool`: whether `agent::serve` started.
- The shape is the design's §6 block. `SettingsCtl { file: PathBuf, last: Mutex<Value>, notice: Mutex<Option<String>> }` and `fn clean(v: &Value) -> Value` work on `serde_json::Value`, so unknown keys survive.

- [ ] **Step 1: Write the failing tests** in `ipc.rs`:
  - `settings_start_at_the_defaults_and_persist`: a new folder gives every default and no notice; after `settings_set({"editor":{"fontSize":15}})` a second `app(dir)` gives 15 and otherwise defaults.
  - `bad_values_fall_back_one_by_one`: the file `{"version":1,"editor":{"fontSize":"big","tabSize":3,"vim":true},"layout":[],"appearance":{"accent":"pink"},"extra":{"keep":1}}` gives `fontSize` 13, `tabSize` 2, `vim` true, the default layout and `amber`; also `fontSize` 24 and 13.5 give 13, `split` 7 gives 0.5, `sidebarWidth` 9000 gives 260; after any `settings_set` the file still has `"extra":{"keep":1}`.
  - `a_broken_settings_file_is_set_aside`: for `{"editor":`, `[1]` and bytes that aren't UTF-8: the defaults, the notice, the old bytes in `settings.json.broken`, and no notice the second time.
  - `a_file_saved_by_notepad_is_read`: `\u{feff}{"editor":{"vim":true}}` gives `vim` true and no notice.
  - `an_edit_made_while_waymark_is_open_survives`: write `tabSize: 4` to the file by hand, then `settings_set({"editor":{"fontSize":15}})`: the file has both. Write half a file, then set `fontSize` 16: the answer is the notice, and the file has 16 and `tabSize` 4.
  - `settings_that_cannot_be_written_say_so`: with a folder in place of `settings.json.tmp`, `settings_set` gives an error and `settings.json` is unchanged.
  - `agent_status_reports_the_endpoint`: `{"running": true}`; in `runtime.rs`, `agent_running()` is false with `agent_endpoint: false`.
- [ ] **Step 2:** Run `cargo test -p waymark-app --test ipc settings` and `cargo test -p waymark-runtime agent_running`. Expected: FAIL (unknown command, no method).
- [ ] **Step 3: Implement.**
  - The three commands are plain, not `async`: Tauri then runs them in the order they were sent, so of two quick changes the later one wins.
  - `settings_set`, under the `last` lock: read the file; use it as the base, or `last` when it is missing or broken (broken: rename it first); merge the patch section by section; `clean`; write a temporary file, sync, rename; keep it as `last`.
  - A symlinked `settings.json` stays a link: write to `fs::canonicalize(&file)` when that works.
- [ ] **Step 4:** Run the Rust check from Global Constraints. Expected: PASS.
- [ ] **Step 5: Commit** `feat(app): settings.json that survives hand edits`.

### Task 2: Settings in the UI

**Files:**
- Create: `app/src/lib/settings.ts`, `app/src/lib/settings.test.ts`
- Modify: `app/src/api.ts`, `app/src/test/fakeVault.ts`, `app/src/index.tsx`, `app/src/App.tsx`, `app/src/App.test.tsx`, `app/src/components/EditorPane.tsx`, `app/src/components/Preview.tsx`

**Interfaces:**
- Consumes: Task 1's commands (the fake answers them here).
- Produces:
  - `type Settings = { version: number; editor: EditorSettings; appearance: { accent: Accent }; layout: Layout }`, with the names and values of Global Constraints; `DEFAULTS: Settings`; `ACCENTS: Record<Accent, string>`.
  - `settings(): Settings`, a signal that starts at `DEFAULTS`.
  - `loadSettings(): Promise<void>`: never rejects.
  - `updateSettings(patch: { editor?: Partial<EditorSettings>; appearance?: …; layout?: Partial<Layout> }): Promise<void>`: changes the signal before it returns; a section the patch doesn't name keeps its identity.
  - `settingsNotice(): string`.
  - `api.settingsGet()`, `api.settingsSet(patch)`, `api.agentStatus()`; in the fake `vault.settings: { value, notice, refuse }`, plus `agent_status` and `plugin:app|version` ("0.1.0").
  - `PANE_EVENT = 'waymark:pane'`, exported by `EditorPane`; detail `'preview'` flips source and preview, `'focus'` focuses the editor, or the preview's `<article>` (now `tabIndex={-1}`). Only the focused pane acts, as for `waymark:table`.

- [ ] **Step 1: Write the failing tests.**
  - `settings.test.ts`:
    - `the old Vim choice moves once`: with `waymark.vim` = `'1'`, after `loadSettings()` `vim` is true, the fake has it and the old key is gone; with `'0'` the key just goes; with `refuse` the key stays for the next start.
    - `a change shows at once, and a late answer doesn't undo it`: `updateSettings` twice without waiting: 15, then 16; `settings()` says 16 straight away and still does after both answers.
    - `the accent is on the page`: `teal` sets `--accent` to `#5fc4a6` on `document.documentElement`, at load and on a change.
    - `a failure is told and the change stays`: with `refuse`, `settingsNotice()` is "Couldn't save your settings: …" and `settings()` has the new value.
  - `App.test.tsx` (`beforeEach` also awaits `loadSettings()`, which puts the signal back; the two tests that set `waymark.vim` use `updateSettings`):
    - `Vim is switched for both panes with one press, and saved`: split, press the footer's "Vim off": both editors have `getCM(view).state.vim`, and the fake has `vim: true`.
    - `the settings notice shows in the banner`, from the start and from a later save.
    - `the pane events act on the focused pane only`.
- [ ] **Step 2:** Run `cd app && pnpm test -- settings App`. Expected: the new tests FAIL.
- [ ] **Step 3: Implement.**
  - `index.tsx` renders after `loadSettings()`, so the window doesn't jump from default widths to saved ones.
  - Remove the old Vim key only after the save worked.
  - `EditorPane` reads Vim from `settings()` through a memo, and `waymark:toggle-vim` goes: with two panes, two listeners would switch it twice. The footer and the palette call `updateSettings`.
- [ ] **Step 4:** Run `cd app && pnpm test && pnpm build`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(tauri): settings live in settings.json`.

### Task 3: One shortcut table

**Files:**
- Create: `app/src/lib/shortcuts.ts`, `app/src/lib/shortcuts.test.ts`
- Modify: `app/src/App.tsx`, `app/src/App.test.tsx`, `app/src/components/Palette.tsx` (+ test), `app/src/components/Sidebar.tsx`, `app/src/components/InfoPanel.tsx`

**Every place that shows a key today** (search for `⌘`, `⇧`, `⌥` and `Ctrl` after the merge, in case one came since):

| Where | Now | Becomes |
|---|---|---|
| `App.tsx` rail | "Search (⌘K)" | "Search (" + `keysOf('palette')` + ")" |
| `App.tsx` empty pane | "New note (⌘N)", "or press ⌘K to open one" | `keysOf` |
| `Sidebar.tsx` search button | "⌘K" | `keysOf` |
| `Sidebar.tsx` empty library | "press ⌘N." | `keysOf` |
| `Sidebar.tsx` new-note menu | "(Today's Note: Ctrl+Shift+D)" | `keysOf`, so a Mac shows ⇧⌘D |
| `InfoPanel.tsx` Remind Me… | title "(⇧⌘R)" | `keysOf` |
| `InfoPanel.tsx` due date | no key shown | title "Due Date… (" + `keysOf('due')` + ")" |
| `Palette.tsx` | no keys shown | each command's key, on the right |
| `README.md` lines 13, 92, 94 | Mac and Ctrl forms side by side | stays |

**Interfaces:**
- Consumes: `settings()`, `updateSettings`, `PANE_EVENT`.
- Produces:
  ```ts
  type ShortcutId = 'palette' | 'newNote' | 'today' | 'closeTab' | 'save' | 'remind' | 'due' | 'split' | 'prevTab' | 'nextTab' | 'focusPane1' | 'focusPane2' | 'togglePreview' // Tasks 7 and 10 add four
  type Shortcut = { id?: ShortcutId; keys: string[]; label: string; group: 'General' | 'Notes' | 'Panes and layout' | 'Editor'; vim?: string[] /* of `keys`, those Vim uses */; note?: true /* needs an open note */ }
  const SHORTCUTS: Shortcut[]
  const formatKeys: (keys: string, mac?: boolean) => string   // mac defaults to /Mac/.test(navigator.platform), read on each call
  const keysOf: (id: ShortcutId) => string                    // the first key, formatted
  function matchShortcut(e: KeyboardEvent): { id: ShortcutId; vim: boolean } | undefined
  ```
  `Palette`'s `Command` gets `hint?: string`.
- The table, in the palette's order. Rows without an id are only shown:

| Group | Keys | Label |
|---|---|---|
| General | `Mod-k`, `Mod-p`ᵛ | Open the palette |
| Notes | `Mod-n`ᵛ | New note |
| | `Mod-Shift-d` | Today's Note |
| | `Mod-w`ᵛ · `Mod-s` | Close tab · Save now |
| | `Mod-Shift-r` · `Mod-Shift-Alt-d` | Remind Me… · Due Date… |
| Panes and layout | `Mod-\` | Split / unsplit |
| | `Mod-[`ᵛ · `Mod-]` | Previous tab · Next tab |
| | `Mod-1` · `Mod-2` | Focus left pane · Focus right pane |
| | `Mod-e`ᵛ | Source / preview |
| Editor (no id) | `Tab` · `Shift-Tab` | Indent, or next table cell · Outdent, or previous table cell |
| | `Enter` | New row (in a table) |
| | `Esc, then Tab` | Leave the editor (within 2 seconds) |
| | `Mod-f`ᵛ · `Mod-d`ᵛ | Find · Select the next match |
| | `Mod-click` · `Mod-z` · `Mod-y`ᵛ | Add a cursor · Undo · Redo |

ᵛ in `vim`. Close tab, Save now, Remind Me…, Due Date… and Source / preview have `note`.

- [ ] **Step 1: Write the failing tests.**
  - `shortcuts.test.ts`:
    - `keys are written for the system`: `Mod-Shift-Alt-d` is `Ctrl+Shift+Alt+D` and, for a Mac, `⇧⌥⌘D`; `Mod-\\` is `Ctrl+\` and `⌘\`; with `navigator.platform` stubbed to `MacIntel`, `keysOf('palette')` is `⌘K`.
    - `modifiers match exactly`: Ctrl+K and ⌘K match `palette`; Ctrl+Shift+K, Ctrl+Alt+K and K match nothing; nor does Ctrl+Shift+Alt+D when `getModifierState('AltGraph')` is true.
    - `other keyboards work`: `{ key: 'т', code: 'KeyN' }` is New note; `{ key: 'd', code: 'KeyH' }` with Ctrl+Shift is Today's Note; `{ key: '&', code: 'Digit1' }` focuses the left pane; `{ key: '∂', code: 'KeyD' }` with ⌘⇧⌥ is Due Date.
    - `no key is used twice`.
    - `the Vim marks are what Vim takes`: for each `Mod-` key that isn't a click, `vim` has it exactly when `Vim.findKey(cm, Vim.vimKeyFromEvent(event, state))` finds something in a new editor's normal mode or its insert mode.
  - `App.test.tsx`:
    - `with Vim on, the editor keeps Vim's keys`: Ctrl+W, Ctrl+N and Ctrl+P sent to `contentDOM` close, make and open nothing, and are still `defaultPrevented`, also in insert mode; the same keys sent to the title act; Ctrl+K in the editor opens the palette.
    - `one press does one thing`: Ctrl+[ in the editor with two tabs changes the tab and not the text.
    - `Ctrl+S saves typing at once`: the fake has it before any timer runs.
    - `Ctrl+1 and Ctrl+2 move the focus; Ctrl+E flips that pane's view`.
    - `unsplit keeps the right pane's tabs`: they are added to the left, without doubles; the right pane's active note stays active if that pane had the focus.
    - `labels name this system's keys`: no `⌘` in `document.body` or in any `title` or `aria-label`; the palette shows `Ctrl+N` beside "New note".
    - `the palette has every key's command`, except its own; with no note open, those with `note` are left out.
    - The branch's dialog test and Ctrl+Shift+D tests stay as they are and pass.
- [ ] **Step 2:** Run `cd app && pnpm test -- shortcuts App Palette`. Expected: the new tests FAIL.
- [ ] **Step 3: Implement.**
  - Matching: Alt and Ctrl/⌘ exactly. Letters by `e.key` with exact Shift, or by `e.code` when `e.key` isn't one ASCII character. Digits by `e.code`. Other signs by `e.key` whatever Shift is, because `/` is Shift+7 on a German keyboard.
  - `onKey` replaces `shortcut(e)` and listens on `window` in the capture phase. In order: no match, return; Vim's key (`vim`, Ctrl without ⌘, Vim on, target inside `.cm-editor`), return and let Vim have it; `preventDefault`; the one dialog check; close the palette unless the key is the palette's own (this replaces the line in `openMade`); run the action.
  - A second listener in the bubble phase calls `preventDefault` for any key that matches the table. It runs after Vim, and stops the web view from acting on a key Vim left alone.
- [ ] **Step 4:** Run `cd app && pnpm test && pnpm build`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(tauri): one table for shortcuts, the palette and key names`.

### Task 4: Editor settings and Tab

**Files:**
- Create: `app/src/lib/editorKeys.ts`, `app/src/lib/editorKeys.test.ts`, `app/src/components/EditorPane.test.tsx`
- Modify: `app/src/components/EditorPane.tsx`

**Who gets Tab.** The first that wants it:

| | Who | When |
|---|---|---|
| 1 | The browser: focus leaves the editor | Within 2 seconds of Esc. CodeMirror checks this before any key handler, so it is also true in a table and in Vim |
| 2 | Vim | Normal mode: jumps forward, like Ctrl+I. In visual mode nothing happens. While inserting it doesn't take Tab |
| 3 | The completion list | It is open. `tables.ts` already steps aside for it |
| 4 | `tables.ts` | The caret is in a table: next cell, and never an indent |
| 5 | The list item | Every selected line that isn't blank is one, outside a code block |
| 6 | The plain indent | Anywhere else |

Esc, then Tab in a table therefore leaves the editor and the table stays as it is. After 2 seconds, or any other key, Tab goes to the next cell again. Shift+Tab takes the same way and never leaves the editor by itself.

**Interfaces:**
- Consumes: `settings().editor`, `tableEditing`.
- Produces: `tabKeys(typing: () => boolean): Extension`, with the same function `tableEditing` gets (false while Vim isn't inserting); and `editorLook(e: EditorSettings): Extension`, for one `Compartment`.

- [ ] **Step 1: Write the failing tests.**
  - `editorKeys.test.ts`, on a real `EditorView` with `vim()` where named, `basicSetup`, `tableEditing`, `tabKeys` and `markdown()`:
    - `Tab nests an item under the one above, Shift+Tab brings it back`: `- a\n- b` ↔ `- a\n  - b`; `1. a\n2. b` ↔ `1. a\n   2. b`; `- [ ] a\n- [ ] b` ↔ `- [ ] a\n  - [ ] b`; with tab size 4, `- b` gets 4; without spaces, one `\t`.
    - `several items move together`; a selection with a plain line in it uses the plain indent on every line.
    - `a dash in a code block is text`: Tab at the caret inserts the indent there.
    - `the plain indent`: 2 spaces, 4, or `\t` at the caret; a selection is indented and never replaced; Shift+Tab takes one level off, and at the margin does nothing but is still taken.
    - `Tab takes an open completion` (wait 100 ms after it opens: CodeMirror ignores the first 75), in a table too.
    - `Tab in a table goes to the next cell`, not an indent.
    - `Esc, then Tab leaves`: the Tab event isn't `defaultPrevented` and the text is unchanged: in plain text, in a table, from Vim's insert mode, from Vim's normal mode. An Esc that closes the completion list doesn't count.
    - `outside insert mode Tab changes nothing`: Vim normal and visual mode; it is taken, and the text is unchanged.
  - `EditorPane.test.tsx`: `settings apply to an open editor and to the next note`: `updateSettings` with `fontSize: 17`, `lineNumbers: true`, `spellCheck: true`, `lineWidth: 'narrow'`: `getComputedStyle` gives 17px, a visible `.cm-gutters` and `72ch`, `spellcheck` is `true`; the text, the selection and undo are unchanged; after another note opens, the same. With the defaults, `.cm-gutters` is `display: none`.
- [ ] **Step 2:** Run `cd app && pnpm test -- editorKeys EditorPane`. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - Leaving: a `domEventObservers` keydown calls `view.setTabFocusMode(2000)` on Esc unless `completionStatus` is `active`. Observers run before Vim, which otherwise swallows the Esc that CodeMirror waits for.
  - Vim's Tab: `Vim.map('<Tab>', '<C-i>', 'normal')`, once at module load. The library doesn't have it.
  - `tabKeys` goes after `tableEditing` in the list. While `typing()` is false or an input method composes, it does nothing to the text.
  - Outdenting an item gives it the indent of the nearest item above that has less, or none.
  - `editorLook`: font size (take it out of `theme`), `max-width` on `.cm-content`, `EditorState.tabSize`, `indentUnit`, `contentAttributes`, and `.cm-gutters { display: none }` without line numbers, so `basicSetup` stays.
  - `.cm-scroller`'s line height becomes `1.7`: 22px is too tight at 20px text. The heading colour in `highlight` becomes `var(--accent)`.
- [ ] **Step 4:** Run `cd app && pnpm test && pnpm build`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(tauri): Tab indents, and the editor's settings`.

### Task 5: Layout maths and the drag handle

**Files:**
- Create: `app/src/lib/layout.ts`, `app/src/lib/layout.test.ts`, `app/src/components/Resizer.tsx`, `app/src/components/Resizer.test.tsx`
- Modify: `app/src/theme.css` (add `.resizer`)

**Interfaces:**
- Consumes: `Layout`.
- Produces:
  ```ts
  type Panel = 'sidebar' | 'info'
  type Fit = { sidebar: number | null; info: number | null; split: number; area: number; sidebarMax: number; infoMax: number } // null: not shown
  function fitLayout(width: number, l: Layout, panes: 1 | 2, asked?: Panel): Fit
  <Resizer label value min max text grows="right" | "left" onChange={(px) => void} onCommit={() => void} onReset={() => void} />
  ```
  - `room` is `width − 44 − 320 × panes`. Panels fit as saved if they can. If not, the one that gives way (the info panel, or the sidebar when `asked` is `'info'`) shrinks to 180, then the other. If both at 180 don't fit, it is hidden, and the other gets what room there is, or is hidden too under 180.
  - `area` is what is left for the panes; `split` keeps both at 320 or more, and is 0.5 when `area` is under 640. `sidebarMax` and `infoMax` are the most a drag may give without hiding anything.
  - `Resizer` works in pixels for all three borders. `grows` is the way the value grows: `left` for the info panel.

- [ ] **Step 1: Write the failing tests.**
  - `layout.test.ts`, `fitLayout` with the default layout unless said:

    | Width, panes | Layout, asked | Sidebar | Info |
    |---|---|---|---|
    | 1400, 1 | | 260 | 232 |
    | 900, 1 | | 260 | 232 |
    | 1100, 1 | 480 and 400 | 480 | 256 |
    | 1044, 2 | | 180 | 180 |
    | 900, 2 | | 216 | hidden |
    | 900, 2 | asked info | hidden | 216 |
    | 800, 2 | | hidden | hidden |
    | 1400, 1 | `sidebarHidden` | hidden | 232 |

    Also: at 1400 with two panes and `split` 0.9, `(1 − split) × area` is 320; for every width from 684 to 2000 with two panes, no panel is under 180 and no pane under 320; dragging to `sidebarMax` hides nothing.
  - `Resizer.test.tsx` (pointer events with `pointerId: 1`, the only one jsdom knows):
    - `is a named separator`: `role="separator"`, `aria-orientation="vertical"`, `aria-valuenow`, `-min`, `-max`, `aria-valuetext` from `text`, `tabindex` 0.
    - `a drag follows the pointer and is saved once`: down at 300, moves to 340 and 400, up: `onChange` with +40 and +100, `onCommit` once; with `grows="left"` the other way round.
    - `a drag that ends outside the window stops there`: a move to −50 gives `min`; `lostpointercapture` or `pointercancel` without `pointerup` commits once; a move with `buttons: 0` ends the drag, and later moves do nothing.
    - `arrow keys move it 16 px`: → with `grows="right"` +16; three presses held down commit once, at `keyup`; leaving the handle with the key down commits too.
    - `double-click and Enter reset`.
- [ ] **Step 2:** Run `cd app && pnpm test -- layout Resizer`. Expected: FAIL.
- [ ] **Step 3: Implement.** `setPointerCapture` on `pointerdown`, so the handle gets the moves outside the window. `mousedown` is prevented, which leaves the caret in the editor. The handle takes no width: the 1 px borders stay where they are, and its hit area is 9 px across, `cursor: col-resize`, `touch-action: none`, above the panels beside it. It shows `--accent` while dragged or focused.
- [ ] **Step 4:** Run `cd app && pnpm test && pnpm build`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(tauri): layout maths and a drag handle`.

### Task 6: The sections of Settings

**Files:**
- Create: `app/src/components/SettingsPanel.tsx`, `app/src/components/SettingsPanel.test.tsx`
- Modify: `app/src/components/SyncPanel.tsx`, `app/src/components/PrivacyPanel.tsx`, and their tests

**Interfaces:**
- Consumes: `settings`, `updateSettings`, `ACCENTS`, `api.agentStatus`, `getVersion` from `@tauri-apps/api/app`.
- Produces:
  - `type Section = 'general' | 'editor' | 'keyboard' | 'sync' | 'agents' | 'export' | 'about'`, and `<SettingsPanel start={Section} onClose={() => void} />`. Keyboard comes with Task 8.
  - From `SyncPanel.tsx`: `SyncSection({ onBlock: (on: boolean) => void })` and `ExportSection()`. From `PrivacyPanel.tsx`: `LockSection({ onBlock })` and `AgentsSwitch()`. The contents move as they are; nothing is written again.
  - Until Task 10, `SyncPanel` and `PrivacyPanel` stay as frames around these, because `App.tsx` uses them.
- Settings is `role="dialog"`, `aria-modal`, `aria-label="Settings"`, at most 760 × 520 px and 94vw × 90vh, with the section list on the left as `<nav aria-label="Settings sections">` (`aria-current="page"`) and a body that scrolls. It takes the focus when it opens. Esc, × and a press on the backdrop close it.

- [ ] **Step 1: Write the failing tests** in `SettingsPanel.test.tsx`:
  - `editor settings apply at once`: each control by its label changes `settings()` and the fake. In Font size, "2" on the way to "20" changes nothing and leaving the field with "99" puts the last size back.
  - `the accent changes the page`: Teal gives `--accent` `#5fc4a6`; four radios in a group named "Accent colour".
  - `spelling is off on Linux`: with `navigator.platform` "Linux x86_64" the checkbox is disabled, beside "Not available on Linux".
  - `agents: the connection, the switch and both copies`: running and not running; the switch calls `set_agents_see_personal`; Copy puts `claude mcp add waymark -- waymark-mcp` and `{"mcpServers":{"waymark":{"command":"waymark-mcp"}}}` (indented by 2) on a stubbed clipboard.
  - `about has the version, the licence and three addresses`: "Waymark 0.1.0", "Open source · MIT OR Apache-2.0", and Documentation, Vim guide and Source code under `https://github.com/thanhphuchuynh/waymark` (`#readme`, `/blob/main/docs/vim.md`).
  - `a key on screen can't be lost`: in Sync, while the recovery key or the server's key shows or a sign-in is on its way, and in General, while the lock recovery key shows: Esc, the backdrop and × don't close, and the section buttons are disabled; afterwards they work.
  - The tests in `SyncPanel.test.tsx` and `PrivacyPanel.test.tsx` render `<SettingsPanel start=…>` with the same assertions. "Done" after the folder's recovery key goes back to the status.
- [ ] **Step 2:** Run `cd app && pnpm test -- SettingsPanel SyncPanel PrivacyPanel`. Expected: the new tests FAIL.
- [ ] **Step 3: Implement.** Native controls (`number`, `select`, `checkbox`, `radio`) with the texts of Global Constraints. General has the accent and "Locked Notes" with `LockSection`.
- [ ] **Step 4:** Run `cd app && pnpm test && pnpm build`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(tauri): the sections of Settings`.

### Task 7: Panels that resize and hide

**Files:**
- Modify: `app/src/App.tsx`, `app/src/App.test.tsx`, `app/src/lib/shortcuts.ts`, `app/src/theme.css`

**Interfaces:**
- Consumes: `fitLayout`, `Resizer`, `settings().layout`, `updateSettings`, `PANE_EVENT`, `DUE_EVENT`.
- Produces: `toggleSidebar` (`Mod-b`, in `vim`, "Show / hide sidebar") and `toggleInfo` (`Mod-Alt-i`, "Show / hide info panel") in Panes and layout; Vim doesn't use Ctrl+Alt+I.

- [ ] **Step 1: Write the failing tests** in `App.test.tsx` (`beforeEach` sets `window.innerWidth` to 1400: at jsdom's 1024 a split hides the info panel):
  - `the sidebar's border`: drag "Resize sidebar" by 100: `--sidebar-w` is `360px` and the fake is called once with `sidebarWidth: 360`; ← gives 344; double-click 260. "Resize info panel" and "Resize panes" likewise, with `split` saved as a fraction.
  - `hiding keeps the width`: Ctrl+B takes Library away and saves `sidebarHidden`; again and it is back at 360. Ctrl+Alt+I does the same for Note details.
  - `a narrow window`: 900 and split: no Note details, Library is there, nothing saved. Ctrl+Alt+I shows Note details and Library goes; Ctrl+B turns that round. At 1400 both are back. A panel hidden by hand stays hidden.
  - `what needs a hidden panel shows it`: with both hidden, the rail's Tags shows Library with the tags; Ctrl+Shift+Alt+D shows Note details with the focus in Due date.
  - `hiding a panel that has the focus gives it to the editor`.
- [ ] **Step 2:** Run `cd app && pnpm test -- App`. Expected: the new tests FAIL.
- [ ] **Step 3: Implement.**
  - `width` follows `resize`, `asked` is a signal, and a drag is a draft laid over `settings().layout` until it commits: only the border that was dragged is saved, so a width shrunk by a small window isn't.
  - Show and hide go by what is on screen, not by the saved flag (ruling 18).
  - `--sidebar-w` and `--info-w` on the row replace the fixed widths and the 1180 px rule in `theme.css`. The panes are `flex: <share> 1 0`.
  - `goTo` shows the sidebar. `newNote`, `openMade` and `waymark://open-note` don't: they show a note.
- [ ] **Step 4:** Run `cd app && pnpm test && pnpm build`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(tauri): resize and hide the panels`.

### Task 8: Shortcut list and Vim help

**Files:**
- Create: `app/src/lib/vimHelp.ts`, `app/src/components/ShortcutsPanel.tsx`, `app/src/components/ShortcutsPanel.test.tsx`, `docs/vim.md`
- Modify: `app/src/components/SettingsPanel.tsx` (+ test): the Keyboard section

**Interfaces:**
- Consumes: `SHORTCUTS`, `formatKeys`, `settings().editor.vim`.
- Produces:
  - `VIM_HELP: { title: string; rows: [keys: string, what: string][] }[]`: Modes; Motions; Operators and text objects; Waymark commands (`:w`, `:q`, `:wq`, `:x`, `:sp`, `:vs`, `:e <title>`); Leaving the editor; Known gaps.
  - `ShortcutsList()` for both places, and `ShortcutsPanel({ onClose })`: `role="dialog"`, `aria-modal`, "Keyboard shortcuts"; it takes the focus; Esc, × and the backdrop close it.
- Known gaps: no `.vimrc`; registers stay inside Waymark except `"+`; locking a note clears registers and macros; `:sp` and `:vs` open the same split.

- [ ] **Step 1: Write the failing tests** in `ShortcutsPanel.test.tsx`:
  - `every row is listed under its group with this system's keys`: loops over `SHORTCUTS`; `Ctrl+N` is beside "New note".
  - `with Vim on, Vim's keys say so`: "Close tab" has "outside the editor, or from the palette"; "Find" has "not with Vim on"; "Open the palette" lists `Ctrl+K` without a remark; with Vim off there is none.
  - `the Vim part is there with Vim on or off`.
  - In `SettingsPanel.test.tsx`: Keyboard shows the same list, under "Shortcuts can't be changed yet."
- [ ] **Step 2:** Run `cd app && pnpm test -- ShortcutsPanel SettingsPanel`. Expected: FAIL.
- [ ] **Step 3: Implement**, and write `docs/vim.md`: `VIM_HELP` in more words, how to turn Vim on (Settings › Editor or the status bar), and which keys Vim takes from Waymark while the editor has the focus. Try each motion and operator you list in a test editor first: list only what the library does.
- [ ] **Step 4:** Run `cd app && pnpm test && pnpm build`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(tauri): the shortcut list and Vim help`.

### Task 9: Vim's `:` commands

**Files:**
- Create: `app/src/lib/vimCommands.ts`, `app/src/lib/vimCommands.test.ts`
- Modify: `app/src/components/EditorPane.tsx`, `app/src/App.tsx`, `app/src/App.test.tsx`

**Interfaces:**
- Consumes: `VIM_HELP`, `saves.flushAll`, `closeTab`, `split`, `openWikilink`.
- Produces:
  - `type VimCommand = 'save' | 'close' | 'saveClose' | 'split' | 'open'`; importing the module defines the seven commands once with `Vim.defineEx`. Each sends `new CustomEvent('waymark:vim', { bubbles: true, detail: { command, arg } })` from `cm.cm6.dom`.
  - `EditorPane` prop `onVim(command: VimCommand, arg?: string)`. `openWikilink` returns whether it found a note.

- [ ] **Step 1: Write the failing tests.**
  - `vimCommands.test.ts`: `every command in the help exists`: each key in `VIM_HELP`'s "Waymark commands" sends its event through `Vim.handleEx`; `:s/a/b/` and `:sort` still work.
  - `App.test.tsx`, Vim on:
    - `:w saves before any timer runs`.
    - `:q closes the tab of its own pane`: split, run it in the right editor while the left has the app's focus; and once typed into Vim's own prompt, with nothing thrown.
    - `:wq and :x save, then close`.
    - `:e Beta opens it; :e Nope says so`: the status bar (`role="status"`) has `No note called “Nope”` until the next note opens; `:e` alone does nothing.
    - `:sp and :vs open the split, and leave one that is open`.
- [ ] **Step 2:** Run `cd app && pnpm test -- vimCommands App`. Expected: FAIL.
- [ ] **Step 3: Implement.** `EditorPane` listens on its host element and calls `onVim` in a `queueMicrotask`: Vim's prompt still uses the editor after the command returns, and `:q` destroys it.
- [ ] **Step 4:** Run `cd app && pnpm test && pnpm build`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(tauri): :w :q :wq :x :sp :vs :e`.

### Task 10: Settings and the list in the window

**Files:**
- Modify: `app/src/App.tsx`, `app/src/App.test.tsx`, `app/src/lib/shortcuts.ts`, `app/src/components/Sidebar.tsx` (+ test), `app/src/components/SettingsPanel.tsx` (+ test), `app/src/components/SyncPanel.tsx`, `app/src/components/PrivacyPanel.tsx`

**Interfaces:**
- Consumes: `SettingsPanel`, `ShortcutsPanel`.
- Produces:
  - `settings` (`Mod-,`, "Settings") and `shortcuts` (`Mod-/`, "Keyboard shortcuts") in General.
  - In `App.tsx`: `openSettings(section: Section = 'general')`, and `dialogOpen(): boolean`, true for Settings, the list, Remind Me and Version History. It replaces the condition in the one dialog check.
  - `SettingsPanel` props `templates`, `dailyTemplate`, `onDailyTemplate`, taken from `Sidebar`, which loses the last two.

- [ ] **Step 1: Write the failing tests.**
  - `App.test.tsx`:
    - `every way into Settings`: Ctrl+, and the rail's new Settings button: General; the rail's Privacy, the palette's Privacy, and Lock Note with no password set: General; the rail's Sync settings, the status bar and the palette's Sync settings: Sync; the palette's Export to Markdown…: Export.
    - `Ctrl+, from the palette closes it`; the same for Ctrl+/.
    - The branch's `no global key acts behind an open dialog` also runs for Settings and Keyboard shortcuts, with every key of the table; "Sync" becomes "Settings".
    - `typing stays out of the note behind a dialog`: Ctrl+, from the editor: the focus is in the dialog, and the row and the footer have `inert`; after Esc they haven't and the editor has the focus. The same for Version History opened from the info panel, whose button gets the focus back, and from the palette, where the editor does.
    - `closing Settings refreshes what it can change`: agents and Personal, the lock, sync and the notes.
  - `SettingsPanel.test.tsx`: the daily picker's three tests from `Sidebar.test.tsx`; `Sidebar.test.tsx`: no "Daily note template" there.
- [ ] **Step 2:** Run `cd app && pnpm test -- App SettingsPanel Sidebar`. Expected: the new tests FAIL.
- [ ] **Step 3: Implement.**
  - Move the picker's markup and its "missing" rule; `chooseDaily` stays in `App.tsx`.
  - Delete the frames `SyncPanel` and `PrivacyPanel`, and `syncOpen` and `privacy`.
  - `inert={dialogOpen()}` on the row and the footer does what a focus trap would. A `createComputed` on `dialogOpen` notes `document.activeElement` before the page changes. On closing it gets the focus back, or the focused pane's editor does if it is gone.
- [ ] **Step 4:** Run `cd app && pnpm test && pnpm build`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(tauri): Settings and the shortcut list`.

### Task 11: Docs and the whole check

**Files:**
- Modify: `README.md`, `docs/architecture.md` (`settings.rs`), `docs/superpowers/specs/2026-12-19-layout-settings-design.md` ("Calls made while building", from the Rulings and any made since)

- [ ] **Step 1: README.**
  - A section "Settings, shortcuts and layout (Windows and Linux)": the panel, Ctrl+/, resizing and hiding, what a narrow window hides, Tab and "Esc, then Tab", a link to `docs/vim.md`.
  - "Where your data lives": `settings.json`, that it can be edited while Waymark is closed, that a wrong value becomes its default, and `settings.json.broken`.
  - Everywhere it says "Windows and Linux: **Privacy**": **Settings › General** for the lock password, **Settings › Agents** for Personal.
  - Known limits: no light theme, no changing of shortcuts, no spell check on Linux, settings don't sync.
- [ ] **Step 2: "Check by hand" for Windows and Linux.** No test here opens a real window, so a person checks, on Windows 11 and on Linux (X11 and Wayland):
  - drag each border fast, out of the window and over its edge, let go there, and come back; the same at 150% display scale;
  - Alt+Tab in the middle of a drag;
  - 900×600 with two panes, then wider and back;
  - Narrator or NVDA, and Orca: each handle says its name and value, and the arrow keys reach it; Settings is announced; nothing behind it is read;
  - on US, German, French and Polish keyboards: `{ } [ ] \ @` with AltGr type in the editor, and Ctrl+Alt+I, Ctrl+/, Ctrl+[, Ctrl+1 work or are missed only as ruling 13 says;
  - Ctrl+P, Ctrl+F, Ctrl+N, Ctrl+Shift+R and Ctrl+S, in and out of the editor, with Vim on and off: no print, find or save window, new window or reload of the web view's own;
  - Vim: `"+y` and `"+p` with another app; Esc then Tab out of the editor and Shift+Tab back in;
  - an input method (Vietnamese Telex, Japanese) with Tab in a list and in a table;
  - spelling on Windows;
  - `settings.json` edited in Notepad, then broken, then read-only; a second start of Waymark while it is open;
  - from v0.1.0 with Vim on: it is still on after the update.
- [ ] **Step 3: Run every suite:** `cargo test --workspace`; `cargo clippy --workspace --all-targets -- -D warnings`; `cd app && pnpm test && pnpm build`. Expected: PASS.
- [ ] **Step 4: Commit** `docs: settings, shortcuts and layout`.
