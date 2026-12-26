# Waymark: resizable layout, editor Tab, Vim help, shortcuts, Settings

Status: approved 2026-12-19; corrected 2026-12-25 to fit the app as it is now
(see the plan's Rulings)
Date: 2026-12-19
Builds on: `2026-12-18-waymark-design.md` (the MVP, merged to main)

## Why

Using the MVP day to day showed gaps that make it feel unfinished next to
editors developers already use:

- The panels have fixed widths, so you can't make room for a long note or a
  wide table.
- Tab in the editor moves focus out of it instead of indenting.
- Vim can be switched on, but nothing says which keys or commands work.
- Only five shortcuts exist and nothing lists them.
- There is no Settings screen. The Vim choice is hidden in web-view storage.

The goal is for a developer to resize, hide and set up Waymark the way they
would VS Code or Zed, and to find every shortcut without reading the source.

## Goals

1. Drag any panel border to resize; hide the sidebar and the info panel.
2. Tab does the expected thing in lists, code and autocomplete.
3. Vim users can see what works, and get Waymark-specific `:` commands.
4. Every shortcut is listed in one place (⌘/).
5. One Settings panel (⌘,) for general, editor, keyboard, sync, agents
   and export.

## Non-goals

- **Rebinding shortcuts.** The list is read-only (user's decision). Rebinding
  can come later.
- **A light theme.** Left out (user's decision). The only choice of looks is
  the accent colour.
- **Synced settings.** Settings stay on each computer (user's decision).
- **A separate Settings window.** Settings open as a panel in the main
  window (approach A, below).

## Anti-goals

- Losing the current Vim on/off choice when settings move.
- A layout where a panel can be dragged to zero width or off screen, with no
  way back.
- Tab trapping keyboard-only users inside the editor.
- A settings file that breaks the app when it's hand-edited badly.

## Approaches

- **A. Settings panel in the main window, saved to `settings.json` (chosen).**
  Opens over the main window like today's Sync panel. The file lives in the
  app's data folder on this computer, can be read and hand-edited, and the
  Rust side can read it. Drag borders are a small component of our own.
- **B. Separate native Settings window.** More Mac-like, but needs a second
  window kept in step with the first, is harder to test, and feels less
  natural on Windows and Linux. Rejected.
- **C. Panel in the main window, saved in web-view storage.** Least code,
  but invisible, not backed up, unreadable by Rust, and wiped if the web
  view's data is cleared. Rejected.

## Design

### 1. Layout

```
│ rail │ sidebar ┃ pane 1        ┃ pane 2        ┃ info │
              drag ┃          drag ┃          drag ┃
```

- A drag handle sits on the sidebar's right edge, between the two panes,
  and on the info panel's left edge. The cursor changes to a resize cursor
  over it; the hit area is wider than the visible 1 px line.
- **Double-click a handle** to reset that border to its default.
- **Defaults:** sidebar 260 px, info panel 232 px, panes split 50/50.
- **Limits:** sidebar 180–480 px, info panel 180–400 px, each editor pane at
  least 320 px. The split is stored as a fraction, not pixels, so it
  survives window resizes.
- **Hiding:** ⌘B toggles the sidebar, ⌥⌘I toggles the info panel. Both are
  also in the ⌘K palette. Hidden panels keep their width for when they come
  back.
- **Small windows:** when there isn't room for every panel at its minimum,
  the info panel is hidden first, then the sidebar; if you have just asked
  for the info panel, the sidebar goes first instead. This replaces the
  current `@media (max-width: 1180px)` shrink rule. Panels hidden this way
  come back when the window grows; panels the user hid stay hidden.
- **Keyboard:** handles are focusable; ←/→ move the border 16 px, so resizing
  doesn't need a mouse.
- Widths and hidden state are saved to `settings.json` (`layout` section),
  written at the end of a drag, not on every pixel.

### 2. Tab in the editor

- **Autocomplete showing:** Tab accepts the suggestion, in a table too.
- **In a table:** Tab and Shift-Tab go to the next and previous cell
  (`2026-12-22-tables-diagrams-math-design.md`).
- **In a list item:** Tab nests the item one level (indent by the list
  marker's width, or the tab size); Shift-Tab moves it out one level. Works
  for `-`, `*`, `+`, `1.` and task items `- [ ]`.
- **In a fenced code block, or elsewhere:** Tab inserts indentation using the
  tab size from Settings (spaces by default); Shift-Tab removes one level.
  With a multi-line selection, it indents or outdents every selected line.
- **Escape hatch:** Esc, then Tab, moves focus out of the editor
  (CodeMirror's standard "Esc releases Tab" behaviour), within 2 seconds and
  also in a table. An Esc that closes the autocomplete list doesn't count.
  The shortcut list and the docs say so.
- **In Vim normal mode** Tab keeps Vim's meaning (jump forward), except
  straight after Esc: Esc then Tab always moves focus out, Vim on or off, so
  nobody is trapped. Vim's jump-forward is still on Ctrl-I. The rules above
  apply in insert mode. *(Builder-check call.)*

### 3. Vim

- **Waymark `:` commands:**
  - `:w` saves now (flushes the pending save).
  - `:q` closes the current tab; `:wq` / `:x` do both.
  - `:sp` and `:vs` open the split pane (Waymark has one split direction;
    both open it).
  - `:e <title>` opens a note by title, the same lookup as `[[links]]`;
    unknown titles show "No note called …" in the status bar.
- **In-app help:** a Vim section in the ⌘/ panel and in Settings › Keyboard.
  It lists the modes, the common motions and operators, the commands above,
  and known gaps (no `.vimrc`, registers don't reach the system clipboard
  unless `"+` is used, locking a note clears registers and macros).
- **Docs:** `docs/vim.md` in the repo with the same content in more detail,
  linked from the README.
- The Vim on/off choice moves to `settings.json` (`editor.vim`). On first
  start the app reads the old `waymark.vim` web-view value, writes it to the
  file and removes the old value.

### 4. Shortcut list (⌘/)

- ⌘/ opens a read-only panel listing every shortcut, grouped: General, Notes,
  Panes and layout, Editor, Vim. It also opens from the palette ("Keyboard
  shortcuts"), and from Settings › Keyboard (same list).
- It shows ⌘ / ⌥ on macOS and Ctrl / Alt on Windows and Linux.
- **One source of truth:** shortcuts are defined in one table in the UI code
  (keys, label, group, action). The key handler, the palette entries and
  this panel all read that table, so the list can't drift from what works.
- **No menu bar of our own.** The Mac now has its own native app, and Windows
  and Linux have none, as today; everything is in the palette.
- Full list for v1:

  | Keys (macOS) | Action |
  |---|---|
  | ⌘K, ⌘P | Open the palette |
  | ⌘N | New note |
  | ⇧⌘D | Today's Note |
  | ⇧⌘R | Remind Me… |
  | ⇧⌥⌘D | Due Date… |
  | ⌘W | Close tab |
  | ⌘\ | Split / unsplit |
  | ⌘B | Show / hide sidebar |
  | ⌥⌘I | Show / hide info panel |
  | ⌘, | Settings |
  | ⌘/ | Keyboard shortcuts |
  | ⌘S | Save now |
  | ⌘[ / ⌘] | Previous / next tab in the pane |
  | ⌘1 / ⌘2 | Focus pane 1 / pane 2 |
  | ⌘E | Toggle source / preview in the focused pane |
  | Tab / ⇧Tab | Indent / outdent (editor) |
  | Esc, Tab | Move focus out of the editor |
  | CodeMirror's own (⌘F find, ⌘D next match, ⌘-click cursors, ⌘Z undo …) | listed under Editor |

- **Vim and Ctrl on Windows and Linux** *(builder-check call)*: there ⌘
  becomes Ctrl, and several app shortcuts (Ctrl-B, -W, -E, -N, -P, -[) are
  Vim keys. Rule: **when Vim is on and the editor has focus, Vim gets
  every Ctrl key it uses**; the app handler only acts on keys Vim doesn't
  use. The shortcut table carries a `vimKey` flag per entry, the ⌘/ list
  shows those entries as "outside the editor, or via ⌘K" when Vim is on, and
  every shortcut is also a palette command, so nothing becomes unreachable.
  On macOS ⌘ never clashes with Vim, so nothing changes there.

### 5. Settings (⌘,)

A panel over the main window, same style as today's Sync panel, with a
section list on the left. Changes apply immediately; there is no Save
button. The sections are the Mac's (`2026-12-22-shared-rules.md` §6), plus
Keyboard and About.

- **General:** accent colour (amber, teal, blue, coral; default amber), with a
  line that a light theme is planned; the lock password for locked notes,
  moved from the Privacy dialog; the daily note template, moved from the
  sidebar. The template is stored in the vault, not in `settings.json`.

- **Editor:** font size (11–20, default 13), line width (narrow 72ch /
  wide 100ch / full, default wide), tab size (2 or 4, default 2), use spaces
  (default on), line numbers (default off), spell check (default off; not
  available on Linux), Vim (default off).
- **Keyboard:** the ⌘/ list and the Vim help, read-only.
- **Sync:** today's Sync panel content, moved here. The rail's Sync button
  and the palette's "Sync settings" open Settings at this section.
- **Agents (MCP):** "Let agents see Personal notes", moved from the Privacy
  dialog (stored in the vault); whether the in-app agent endpoint is running;
  and a copy button for `claude mcp add waymark -- waymark-mcp` plus a JSON
  config block for other MCP clients.
- **Export:** today's export controls (export once, keep a mirror folder up
  to date, stop), moved here.
- **About:** version, licence, and the addresses of the docs and the repo, to
  copy.

### 6. `settings.json`

- **Where:** in the app's data folder, beside `export.json` (respects
  `WAYMARK_DATA_DIR`). Not inside the synced vault.
- **Shape:**
  ```json
  {
    "version": 1,
    "editor": { "fontSize": 13, "lineWidth": "wide", "tabSize": 2,
                "useSpaces": true, "lineNumbers": false,
                "spellCheck": false, "vim": false },
    "appearance": { "accent": "amber" },
    "layout": { "sidebarWidth": 260, "infoWidth": 232, "split": 0.5,
                "sidebarHidden": false, "infoHidden": false }
  }
  ```
- **Robust to hand edits:** unknown keys are kept; missing, invalid or
  out-of-range values fall back to their defaults one by one; an edit made
  while Waymark is open is kept and used from the next start; a file that doesn't parse is
  renamed to `settings.json.broken` and defaults are used, with a one-line
  notice in the app. The app never refuses to start because of it.
- **Writing:** temp file then rename, like `vault.json`. Rust owns the file
  (two commands: `settings_get`, `settings_set`); the UI keeps an in-memory
  copy and writes on change.
- Export and sync keep their own existing files (`export.json`,
  `vault.json`); this design doesn't move them.

## Constraints

- Desktop only (macOS, Windows, Linux), same Tauri 2 / SolidJS / CodeMirror 6
  stack. No new UI libraries.
- Must work at the minimum window size, 900×600.
- Keyboard-accessible: every control reachable without a mouse, handles and
  Settings controls labelled for screen readers.
- Tests as in the MVP: Rust tests for the settings file, UI tests for the
  layout, Tab rules, shortcut table and Settings panel.

## Left to the builder

- Exact component structure and file names.
- The visual details of handles, the Settings section list and the ⌘/ panel,
  following the existing v2 style.
- Which CodeMirror built-ins to reuse for list indenting and Tab
  (`indentWithTab`, `insertTab`, markdown keymap) versus small custom
  commands.
- Whether layout widths are written on drag end or debounced, as long as a
  drag doesn't write on every mouse move.

## Calls made while building

Where these differ from the text above, these hold.

**Settings and `settings.json`**

- There is no macOS menu bar with these commands: releases don't ship this app on a Mac.
- The Privacy dialog is gone. The rail's Privacy button, and Lock Note while locking isn't set up or is locked, open Settings › General.
- Agents says whether the agent connection runs, not how many agents are connected.
- About shows addresses to copy; the app can't open a browser.
- Spell check is off on Linux and its switch is disabled there.
- Line numbers are off after the update.
- What is left open (preview or source per pane, open notebooks, sort, group by due date) stays in web-view storage.
- A value outside its limits becomes the default, not the nearest limit.
- Each write reads the file again and changes only its own keys. A read-only file is not replaced.
- A setting whose save failed is sent again with the next change; the notice stays until all are saved.

**Keys**

- Ctrl and ⌘ both count on every system; only the labels differ.
- App shortcuts come before CodeMirror's: in the editor Ctrl+[ and Ctrl+] no longer indent, and Ctrl+/ no longer comments a line.
- Modifiers must match exactly, and AltGr is never a shortcut.
- With Vim on, the list says of Find "not in Vim's Normal mode".
- Unsplit keeps the right pane's tabs by adding them to the left one.
- Ctrl+N gives the keyboard to the new note.
- Undo with nothing left in the title or tag field stops there; it doesn't go on in the text.

**Tab**

- A nested item is indented by the marker width of the item above, or the tab size if that is more.
- Tab and Shift+Tab move an item with everything under it; a wrapped line at the margin moves too.
- A moved item is numbered for its new place: 1 when it is the first there, else one more than the item before it (moved out with no numbered item before it, it keeps its number). Items inside it keep theirs.
- After Shift+Tab, numbered items that end up under the moved one count from 1, or on from its last numbered sub-item.
- An Esc that closes the completion list doesn't count for "Esc, then Tab".
- A Tab that ends a word being composed does nothing else.

**Vim**

- `:e` opens only the note with exactly that title (NFC, trimmed, letter case ignored), not the first search hit as `[[links]]` do.

**Layout**

- Line width applies to the editor only, and text stays on the left.
- The panel you ask for wins: when there isn't room, the other one goes.
- Whatever needs a hidden panel shows it.
- Hiding one side panel in a narrow window doesn't bring in the other that was out for lack of room, until you ask for it or the window or the panes change.
- Enter on a handle resets it.
- A hidden panel is taken out of the page: it forgets its scroll position. A half-typed notebook name is kept, as when clicking elsewhere.

**The web view**

- Right-click gives the web view's menu only in a field, on selected text and on a picture in the preview; never on a link, or a picture inside one.
- A dropped file or link never replaces the app; a link dropped on a field goes in as text.
- A picture that is stored only after its note was left goes to the end of that note, or a message says it wasn't added.

