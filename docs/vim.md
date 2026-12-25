# Vim mode

This is about the Waymark app for Windows and Linux.

## Turning it on

Open Settings › Editor and tick **Vim mode**, or click **Vim off** in the status bar. The status bar then shows the mode (`Vim · NORMAL`, `Vim · INSERT`, `Vim · VISUAL`). The palette has **Toggle Vim** too.

## Modes

The editor starts in Normal mode, where keys are commands.

| Keys | What they do |
|---|---|
| `i` `a` | Insert before or after the cursor |
| `I` `A` | Insert at the start or end of the line |
| `o` `O` | Open a new line below or above, and insert |
| `gi` | Insert where you last did |
| `R` | Replace: what you type goes over the text |
| `v` `V` `Ctrl+V` | Select characters, whole lines, or a block |
| `Esc` or `Ctrl+[` | Back to Normal mode |
| `Ctrl+O` | While inserting: run one Normal command, then go on inserting |

## Motions

A number in front repeats a motion: `3w` is three words on.

| Keys | Where the cursor goes |
|---|---|
| `h` `j` `k` `l` | Left, down, up, right |
| `w` `b` | Next word, previous word |
| `e` `ge` | End of the word, end of the previous word |
| `W` `B` `E` | The same, where only spaces split words |
| `0` `^` `$` | Start of the line, its first character that isn't a space, its end |
| `gg` `G` `3G` | First line, last line, line 3 |
| `{` `}` | Previous or next blank line |
| `(` `)` | Previous or next sentence |
| `%` | The matching bracket |
| `f` `F` then a character | To that character on the line, forwards or back |
| `t` `T` then a character | Just short of it |
| `;` `,` | Repeat the last `f` or `t`, the same way or the other |
| `/` `?` | Search forwards or back; `n` and `N` go on |
| `*` `#` | Search for the word under the cursor, forwards or back |
| `ma`, then `` `a `` or `'a` | Set mark `a`; go back to it, or to its line |
| `Ctrl+O` | Back to where you jumped from |

## Operators and text objects

An operator works on what a motion or a text object covers: `dw` deletes to the next word, `ci(` changes what is inside the brackets.

| Keys | What they do |
|---|---|
| `d` `c` `y` | Delete, change, copy |
| `dd` `cc` `yy` | The same, for the whole line |
| `D` `C` | Delete or change to the end of the line |
| `x` `X` | Delete the character under or before the cursor |
| `s` `S` | Change the character or the line |
| `r` `~` | Replace one character; swap its case |
| `>` `<` | Indent or outdent (`>>` for one line) |
| `gu` `gU` `g~` | Lower case, upper case, swap case |
| `p` `P` | Paste after or before |
| `J` | Join lines |
| `u` `Ctrl+R` | Undo, redo |
| `.` | Repeat the last change |
| `Ctrl+A` `Ctrl+X` | Add one to the number, or take one away |
| `"a` before `y`, `d` or `p` | Use register `a` |
| `qa` … `q`, then `@a` | Record a macro, then replay it; `@@` replays it again |

| Text object | What it covers |
|---|---|
| `iw` `aw` | The word, or the word with its space |
| `iW` | The word, where only spaces split words |
| `i(` `i[` `i{` `i<` | Inside the brackets; `a(` and so on take the brackets too. `ib` and `iB` stand for `i(` and `i{` |
| `i"` `i'` `` i` `` | Inside the quotes; `a"` takes the quotes too |
| `ip` `ap` | The paragraph |
| `is` `as` | The sentence |

When selecting, `o` goes to the other end of the selection. `gv` selects the last selection again.

While inserting, `Ctrl+W` deletes the word before the cursor, `Ctrl+U` deletes back to the start of the line, `Ctrl+T` and `Ctrl+D` indent and outdent, and `Ctrl+R` then a register name pastes that register.

On the command line, `:s/old/new/` replaces the first match on the line, `:%s/old/new/g` everywhere, and `:sort` sorts the lines.

## Waymark commands

| Command | What it does |
|---|---|
| `:w` | Save now (Waymark also saves as you type) |
| `:q` | Close the tab |
| `:wq` or `:x` | Save, then close the tab |
| `:sp` or `:vs` | Open the split |
| `:e <title>` | Open the note with that title |

## Keys Vim takes from Waymark

While the editor has the focus, these keys belong to Vim.

- For the palette, a new note, closing a tab, the preview, the previous tab and the sidebar: use the palette (`Ctrl+K`), or click outside the editor first.
- To find: `/`, or `Ctrl+F` while inserting.
- To redo: `Ctrl+R`, or `Ctrl+Y` while inserting.
- For the next match: `*` goes to the next place the word under the cursor is, and `cgn` then `.` changes one match after another.

| Key | In Waymark | With Vim, in the editor |
|---|---|---|
| `Ctrl+P` | Open the palette | Up a line; nothing while inserting. `Ctrl+K` still opens the palette |
| `Ctrl+N` | New note | Down a line; nothing while inserting |
| `Ctrl+W` | Close tab | Deletes a word while inserting; otherwise nothing |
| `Ctrl+E` | Source / preview | Scrolls a line down; nothing while inserting |
| `Ctrl+[` | Previous tab | `Esc` |
| `Ctrl+F` | Find | A page down; it still opens Find while inserting |
| `Ctrl+D` | Select the next match | Half a page down; outdents while inserting |
| `Ctrl+Y` | Redo | Scrolls a line up; redoes while inserting |
| `Ctrl+B` | Show / hide sidebar | A page up; nothing while inserting |
| `Ctrl+A` | Select all | Adds one to the number; selects all while inserting |
| `Ctrl+X` | Cut | Takes one from the number; cuts while inserting |

`Ctrl+V` selects a block in Normal mode, so paste with `"+p` there; while inserting, `Ctrl+V` pastes as usual. `Ctrl+C` copies when text is selected, and is `Esc` otherwise.

## Leaving the editor

Press `Esc`, then `Tab` within 2 seconds, to move to the next control. `Ctrl+K` opens the palette from any mode.

## Known gaps

- There is no `.vimrc`: keys can't be remapped.
- Registers stay inside Waymark, except `"+`, which is the system clipboard.
- Locking a note clears registers and macros.
- `:sp` and `:vs` open the same split.
- `Ctrl+P`, `Ctrl+N` and `Ctrl+E` do nothing while inserting.
