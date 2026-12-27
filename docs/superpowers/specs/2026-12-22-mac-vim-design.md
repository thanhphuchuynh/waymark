# Vim mode for the Mac app: design

Status: approved 2026-12-22
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.
Mockup: Waymark mockup canvas, board MacVim ("Vim mode, Shortcuts and widgets" row), approved 2026-12-22.

## Intent and why

Vim is the one editor feature the Tauri app has (through `@replit/codemirror-vim`) and the Mac app doesn't. Developers who live in Vim notice at once and won't switch to a notes app that makes them reach for the mouse. Waymark's audience is exactly these people.

## Goals

1. A Vim layer over the Mac styled editor: Normal, Insert, Visual, Visual Line, Replace and Command-line modes.
2. The common Vim vocabulary listed below, with counts and `.` repeat. This list is the scope (the Tauri app's full CodeMirror Vim does more; it has a help page, `docs/vim.md`, and Waymark's `:` commands by now).
3. A Vim bar at the bottom of the editor: mode label, keys typed so far, command line, line and column.
4. Waymark commands: `:w` (save now), `:q` (close the tab or window), `:wq`/`:x`, `:e <title>` (open a note, Tab completes from note titles), `:sp`/`:vs` (a new window tab opened on the same note, as the Mac has no split panes; `openTab(_:note:)` does that), `:noh`.
5. Off by default; Settings › Editor › "Vim mode". A help page in the "Markdown & Shortcuts" window lists what works and what doesn't.

## Non-goals

- Macros (`q`, `@`), marks across notes, named registers beyond `"` and `+`/`*`, `:s` substitution, ex ranges, `.vimrc`, plugins, key remapping.
- Vim in quick capture, the title field or other text fields (editor body only).

## Anti-goals

- Vim must never break the editor's guarantees: one undo stack (Vim `u`/`⌃r` are the editor's ⌘Z/⇧⌘Z), IME composition (Japanese, Chinese) works in Insert mode, ⌘ shortcuts keep working in every mode, the agent bar and styled Markdown are unchanged.
- No surprise: with Vim off, nothing about the editor changes.

## Constraints

- Mac editor: `MarkdownTextView` (NSTextView, TextKit 2) inside `StyledEditor`; Tab, ↩ in tables, list indent and Escape are handled there today (`doCommandBy`, `cancelOperation`). Tables, diagrams and formulas are drawn closed and open where the cursor is; a table lines up as you leave it. macOS 15+, Swift 6.
- Positions are UTF-16 in the bridge; Vim motions work on grapheme clusters (an emoji is one character).

## Approaches

1. **Our own Vim engine in WaymarkKit (picked).** A pure Swift state machine (`VimEngine`) that takes key events and the text plus selection, and returns edits, a new selection and the bar's state. The editor view applies them through its normal edit path. Testable without any UI; owns exactly the subset we support. Cost: we write and maintain it.
2. **Embed Neovim** (as VimR does) and mirror text both ways. Full Vim, but a process per editor, a second source of truth for the text, and broken IME and styling. Rejected.
3. **Run the CodeMirror Vim add-on in a hidden web view.** Same behaviour as Tauri, but it needs a CodeMirror document kept in sync with TextKit on every key. Rejected as fragile.

## Design

### Engine (WaymarkKit, `VimEngine`)

- Input: a key (characters, key code, modifiers), the text (as `NSString` for UTF-16), the selection. Output: at most one `TextCommand` (an edit and the selection after it), whether the key was consumed, mode, pending keys and a message. The command line isn't the engine's: it is a text field in the bar, so input methods and ⌘V work in it.
- Keys with ⌘ are never consumed (menus win). In Insert mode only Esc and ⌃[ are consumed (and ⌃o for one Normal command); everything else, including IME, goes to the text view.
- **Motions:** `h j k l`, `w W b B e E ge`, `0 ^ $`, `gg G` (with count = line), `f F t T ; ,`, `%`, `{ }` (paragraphs), `H M L`, `⌃d ⌃u ⌃f ⌃b`, `*` `#`, `/ ?` with `n N`.
  - `j`/`k` move by logical line (not wrapped display line); `gj`/`gk` by display line.
- **Operators:** `d c y`, `>` `<` (list items only, using the list-indent rules; on other lines they do nothing and beep, because indenting a paragraph four spaces would turn it into a code block), `gu gU g~`, with motions, counts and doubled forms (`dd`, `cc`, `yy`, `>>`).
- **Text objects:** `iw aw iW aW`, `i" a" i' a' i\` a\``, `i( a( ib ab`, `i[ a[`, `i{ a{ iB aB`, `ip ap`.
- **Other Normal commands:** `x X s S r R`, `i a I A o O`, `p P`, `J`, `~`, `u ⌃r`, `.`, `v V`, `gv`, `zz zt zb`, `:`.
- **Registers:** the unnamed register is the system clipboard (`"+`/`"*` are the same); yanks and deletes copy to it. Linewise yanks paste as lines.
- **Undo:** each Normal-mode command, and each Insert session, is one undo step on the text view's undo manager.
- `.` repeats the last change, including an Insert session's typed text.

### Editor integration (Mac app)

- `MarkdownTextView` hands key-downs to the engine first when Vim is on; consumed keys stop there.
- Normal and Visual draw a block cursor over the character under the cursor (drawn, not a selection); Insert shows the normal caret.
- Esc in Normal mode with nothing pending does nothing (it doesn't open NSTextView's word-completion popup).
- **Leaving the editor by keyboard:** with Vim on, Tab in Normal mode moves focus to the next control (`selectNextKeyView`), ⇧Tab to the previous. In Insert mode Tab keeps today's behaviour (table cells, list indent, else a tab character). With Vim off, nothing changes.
- **Selections and mode:**
  - Clicking moves the cursor and keeps the current mode.
  - A mouse drag in Normal mode enters Visual; in Insert mode it stays Insert (a plain text selection).
  - Any other non-empty selection that appears while in Normal mode (⌘A, Find, Find Next, `[[` completion) enters Visual, so the next key acts on it the way Vim would.
  - Format commands (⌘B etc.) keep the current mode; in Normal mode the selection collapses to its start afterwards.
  - Agent reloads keep the mode and move the cursor as today.

### Vim bar

- 30 px bar under the editor, shown only with Vim on: mode label (NORMAL blue, INSERT green, VISUAL purple, COMMAND), pending keys (`d2`), the command line when typing `:`, messages (`E492: Not a command: foo`, `Saved`), and `Ln, Col`.
- `:e` completion: a list of matching note titles above the bar (case-insensitive prefix, then substring; up to 8), Tab and ⇧Tab move, ↩ opens, Esc cancels. `:e` with no match shows "No note called …".

### Help

- "Markdown & Shortcuts" window gains a Vim section: modes, motions, operators, text objects, Waymark commands, and "Not supported: macros, marks across notes, named registers, `:s`, plugins".

## Calls made after the builder check

- The design's own list is the scope, not the Tauri app's.
- Normal-mode Esc does nothing; Normal-mode Tab leaves the editor (Vim on only).
- Mouse drags enter Visual from Normal only; other selections in Normal enter Visual.
- `>>`/`<<` only indent list items.
- `:sp`/`:vs` open a window tab on the note, as the Backlinks work does.

## Left to the builder

The engine's internal structure, key-event normalisation, exact drawing of the block cursor, message wording beyond the examples, and the test layout (the engine is tested with plain text and selections, no UI).
