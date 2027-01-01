# One desktop app on Rune: design

Status: written 2026-12-31. The boards are approved ([rune-app](../../design/rune-app/index.html)); five decisions in §13 are open. The plan for the first stage: [ground](../plans/2026-12-31-rune-app-plan-1-ground.md).
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs, but for the keys in §6, which replace its §7 for the new app.

**Tried** means: it ran in the trial, most of it without a screen. **Read** means: we saw it in the code or its docs. **Guess** means what it says.

## 1. What we make

One desktop app for the Mac, Windows and Linux, written in Rust with [Rune](https://github.com/anomalyco/rune). It replaces two front ends: the Mac app in SwiftUI and the Windows and Linux app in TypeScript. The core, the vault, sync, the server, the agents' interface and the iPhone app stay as they are.

Why: every feature is built twice today, and the two apps differ in keys, editor and look.

Rules that win over everything below:

1. No typed word is lost.
2. The present apps can be released on any day until the switch.
3. The new app writes nothing the old apps can't read.
4. Every rule that isn't drawing can be reached by a plain test, without a window.

**The stop rule.** Two things can only be checked by a person at a real Mac: Vietnamese typed with the system's Telex and with UniKey, EVKey or OpenKey, and VoiceOver through the lists and the text. Neither is checked yet. The steps are in the trial's document, `2026-12-30-rune-trial.md`, which comes into `main` with the plan's first task. If one fails and can't be mended in a few days, the move ends there. The rules in `app-logic` then still serve the present apps. The first plan was to build only tasks 1 and 2 until then. On 2026-12-31 we chose to go on without waiting, to save time: if the check fails, more work is lost. It is still owed, and comes before the first opening of real notes.

## 2. What the trial found

A window with notebooks, a list and an editor over a real vault, about 5,400 lines with its tests.

| Question | Answer | How we know |
|---|---|---|
| Markdown stays byte for byte | yes, Windows line ends too | tried |
| Vietnamese in three styles of input method, in twelve places | nothing lost or doubled, one undo a word | tried without a screen; a real keyboard: open |
| Tables and pictures drawn in place of their source | yes | tried |
| The line you look at stays when something above changes | at most 0.5 pt over some 14,000 frames | tried; a real trackpad: open |
| A change from sync or an agent while typing | the caret stays in its words; it waits while a word is composed | tried |
| Marks hidden but on the caret's line | holds, also with a word composed beside the marks | tried without a screen; a real keyboard: open |
| A letter, on the window's thread | 0.7 ms in 10 KB, 1.2 in 100 KB, 7.5 in 1 MB, 23 in 1 MB with 100 blocks | measured, release build |
| Opening a note | 12 ms for 10 KB, 44 for 100 KB, 425 to 510 for 1 MB, up to 850 with 100 blocks | measured |
| Another width | 80 to 99 ms for 100 KB with 20 blocks, 690 to 776 for 1 MB with 100 | measured |
| Memory | 24 MB, 76 with the graphics card; up to 388 after notes of 1 MB | measured |
| The tree a screen reader is given | right | tried; VoiceOver itself: open |
| Windows, Linux | not run | open: comes right after stage 1 |

What we keep from the trial, because the simple way didn't do:

- **Our own undo.** A text from outside must not be undone as if it was typed, and a composed word is one step.
- **The height of a drawn block is guessed, read back and corrected in the same frame.** To let Rune measure each block costs 815 ms a letter in the largest test note.
- **Changes that arrive from the vault's thread are marked to be animated,** as Rune shows them at once by itself.
- **The sidebar's slide is our own,** so that the scroll place can be held at every step.

## 3. The parts

| Part | What it does | What it may use |
|---|---|---|
| `crates/core`, `crates/runtime` | as now: notes, vault, sync, locks, saving, agents | no window |
| `crates/app-logic` | every rule the front ends share: open notes and saves, text commands, Markdown blocks, tables, Vim, lists, keys, words, dates, layout | core's types; no window, thread or clock |
| `desktop/` | the app: threads, windows, drawing | all of the above, and Rune |
| `desktop/mac-bridge/` (stage 3) | what only Swift can do: Touch ID, transcripts, text in pictures | the system |

`desktop/` is a workspace of its own, because Rune wants Rust 1.99.1 and the rest doesn't.

```
desktop/src/
  main.rs            arguments, which folder
  app.rs             App: what all windows share; hands on events and orders
  commands.rs        from a key or a menu to a command, and to who does it
  theme.rs           colours, sizes, movement
  state/open.rs      opening the vault, the copy, what is shown when it can't
  state/worker.rs    the vault's thread
  state/library.rs   the lists: what is chosen, searched, sorted
  state/locks.rs     unlocking and locking
  editor/            all that touches Rune's text field
  views/             drawing: window, bar, sidebar, list, editor, dialogs
```

Two borders are kept: only `editor/` calls Rune's text editing, and only `system/` calls Rune's tray, shortcuts and Spotlight (stage 3), and the Mac's notification centre (stage 2). So a new version of Rune is mended in few places.

**Rune is pinned to one commit.** It has no release yet. We raise the commit on purpose, at most once a month, as a task of its own, with pictures of every screen before and after. We keep a mirror of the pinned commit.

## 4. State and threads

One process, one state. `App` holds the vault's thread, the lists and `Notes` (below). A window holds what only it has: panes, sidebar, scroll. A note open in two windows is one open note.

**The window's thread never waits for the vault.** One thread owns the vault and does jobs in order. Each job has a number, a ticket, and its answer carries it. Answers come back through a channel and wake the window. Pictures are decoded on Rune's threads. The one place where the window waits is quitting, for at most one second (§5).

**`Notes` is the state machine for open notes,** in `app-logic`, built and tested. The app tells it events, does its orders in their order, and decides nothing itself:

```
key or click ─> pane ─> Event ─> Notes::handle ─> Orders ─┬─> pane: show, edit, end the word
                                                          ├─> vault's thread: job with a ticket
vault's thread: answer ─> Event ─────────────────────────┘
```

- An edit has places in bytes, a line end is `\n`. `Notes` turns this into what the vault wants, and keeps the note's own line ends.
- Each text put into a pane has a stamp. Letters for an older text go nowhere silently: they come back in a message.
- A pane that is on its way shows no editor, so no letter goes into the wrong note.
- A change from outside waits while a word is composed.
- A save that failed is sent again. We never guess whether it landed: a doubled word is better than a lost one.
- It was tested with 100,000 random runs against a model of the vault and 2,000 against the real one.

**Every edit goes one way.** Typing, a text command, a tick, a completed link, undo and later Vim all change the field, then the same function finds what changed, adds it to our undo and tells `Notes`.

**Keys** come in this order: the word being composed has the first right; then our table of commands; then the text's own (Vim, tables, lists); then Rune's field. The Mac's menu bar comes before all of them, so every menu command first ends the word being composed.

## 5. Safety of words

**The copy before the first opening.** The first time the new app opens a vault that others have used, it copies the vault's folder, while it holds the vault's lock and before it opens anything. The copy has notes, workspace, waiting edits, sync state and media. It leaves out the lock file, the agents' address and the search index, which is built again from the notes. It is written under another name and renamed when it is whole. If it can't be made, the vault isn't opened: the screen says why and has Try Again. On a Mac's own file system such a copy takes next to no room.

**The way back.** The old apps go on opening the same vault. A test opens a vault with core 0.2.0 after the new app has written in it, an edited locked note included. The new app doesn't raise the version of the search index before the old apps do. If the old core can't read a newer index, removing the index files is part of the way back, and the test does just that.

**One app at a time.** `vault.lock` belongs to one process. If another app has the vault, the window says "Waymark is open in another app." with Try Again.

**A build from the source never opens the real vault.** It needs `--data-dir`, and refuses the real folder. Only the packaged app opens the real one.

**Quitting.**

1. End the word being composed.
2. Stop the sync round.
3. Everything typed goes to the vault, and from there to the disk.
4. Then the runtime shuts down, and the app ends.

It waits a second in place, which nearly always is enough, also when the person logs out. If not, the window stays and says so. After five seconds, or if saving failed, it asks: Quit Anyway, Cancel, and Copy Text for the note that isn't saved. If the last step fails, it begins again.

**When the disk is full** the bar over the note appears at once, with Copy Text. The app keeps the edits and tries again every two seconds.

**Locks.** Locked notes lock on sleep, when the screen locks, after the idle time, and with Lock Now. Then every trace of their text in the app goes: the pane, undo, drawn blocks, pictures, links, the scroll place, later Vim's registers and any copy made for a preview. A recording is ended and saved first. Letters typed in that moment are kept sealed by the vault and join the note after the unlock. Unlocking and typing in a locked note starts the idle time again.

**What comes from outside is not trusted:** a link in a note opens only as `http`, `https`, `mailto` or `tel`, and only by a click with ⌘ or on its arrow. HTML in a note is shown as text.

**Known limits, as today:** a crash within half a second loses what was typed in that time. An edit that came late for a locked note can be there twice, if saving it failed and its file couldn't be removed either. A half-composed word, left for five minutes in a locked note while a sync holds the vault for more than four seconds, stays in memory until the unlock: it is lost if the app ends before that.

## 6. Keys

The Mac's meaning wins. Elsewhere Ctrl stands for ⌘, and what the Mac does with ⌥⌘ is in the menu only where a system or keyboard already uses Ctrl+Alt with that key. One table, `COMMANDS` in `crates/app-logic/src/keys.rs`, feeds menus, key handling and the help window. Rows not listed here stay as they are there and are the same on all systems.

| Command | Mac | Windows, Linux | What was settled |
|---|---|---|---|
| Open the palette | ⌘O, ⌘P | Ctrl+O, Ctrl+P | Ctrl+K becomes Link. ⌘P goes to printing when there is printing |
| Bold, Italic, Code, Link | ⌘B ⌘I ⌘E ⌘K | Ctrl+B I E K | sidebar, preview and palette give them up |
| Heading 1–3 | ⌘1–3 | Ctrl+1–3 | "focus pane 1, 2" go |
| Checkbox | ⇧⌘L | Ctrl+Shift+L | new elsewhere |
| Other pane | F6 | F6 | in place of Ctrl+1 and Ctrl+2 |
| Sidebar | ⌃⌘S | Ctrl+Shift+S | Ctrl+B is Bold |
| Source or preview | – | – | goes, with the preview |
| Previous, next tab | ⌘[ ⌘], ⌃⇧Tab ⌃Tab | Ctrl+[ Ctrl+], Ctrl+Shift+Tab, Ctrl+Tab | new on the Mac |
| Previous, next day | ⌘[ ⌘] | Ctrl+[ Ctrl+] | in the Journal the day wins, not the tab |
| Redo | ⇧⌘Z | Ctrl+Shift+Z, Ctrl+Y | both |
| New tab, new window | ⌘T, ⇧⌘N | Ctrl+T, Ctrl+Shift+N | new elsewhere |
| Pin, Import | ⇧⌘P, ⇧⌘I | Ctrl+Shift+P, Ctrl+Shift+I | new elsewhere |
| Find and replace | ⌥⌘F | Ctrl+H | the habit there |
| Select the next match | ⌘D | Ctrl+D | new on the Mac |
| Add a cursor | ⌥-click | Alt+click | ⌘-click opens a link |
| Move to Trash, in the list | ⌘⌫, ⌦ | Delete | ⌘⌫ isn't a habit there |
| Info panel, history, record | ⌥⌘I, ⌥⌘Y, ⌥⌘R | Ctrl+Alt+I, Y, R | a key typed with AltGr is never taken for these |
| Templates 1–9 | ⌥⌘1–9 | menu | AltGr with digits types signs |
| Insert table, line up, row below, column right | ⌥⌘T, ⌥⌘L, ⌥⌘↓, ⌥⌘→ | menu | Linux desktops use Ctrl+Alt with these |
| Lock Now | ⌃⌘L | menu | the same |
| Quick note | ⌃⌥Space | Ctrl+Alt+Space | from everywhere; can be changed in Settings |
| Save, discard, close the quick note | ⌘↩, ⌘⌫, Esc | Ctrl+Enter, Ctrl+Backspace, Esc | new elsewhere |
| Play, open image, back to the text | Space, Space, Esc | the same | new elsewhere |
| Quit | ⌘Q | Ctrl+Q | new elsewhere |
| Leave the text with Tab | Esc, then Tab | Esc, then Tab | new on the Mac |

With Vim on, Windows and Linux leave Vim its Ctrl keys while it has the text: those marked today, and O, P, B, E, H, T, D and Y. The palette is then `:e` or the menu. ⌘ is never Vim's.

`Mod-Alt-ArrowLeft`, `Mod-Alt-.`, `Mod-Shift-h`, `Mod-Alt-m` and `Mod-j` stay free: planned features have them (shared rules §7).

## 7. The look

The boards are the measure. Their colours, sizes and springs are one file, `theme.rs`; Task 1 of the plan has the values. What the owner chose:

- **1B: marks are hidden but on the caret's line.** `**`, `#` and `[[` show on the lines the selection touches, after the mouse is let go. Copying always gives Markdown.
- **2B: the chosen note's row is amber.** Amber means "you are here", and today. Blue leads somewhere, teal is done or saved, coral needs you.
- **3B: a row is one line, title and date.** Signs for pinned, locked, edited by an agent and reminder stand before the date. A due date takes the date's place, coral when it is late. While searching a second line shows the words around the hit.
- **4B: tabs show from two on.** The bar is always 48 high, so nothing jumps when the second tab comes.
- **No bounce but for a tick and an opened lock.** Everything else moves in 250 ms and leaves in 200. Marks and bars never move. A held key jumps. With Reduce Motion things fade for 90 ms or change at once. At rest nothing is drawn.

Sizes that decide the layout: sidebar 228, list 296, text at most 640 wide, smallest window 640. Under 900 the sidebar lies over the list, and there is one pane. Windows and Linux have their window buttons at the right and one menu button at the left.

## 8. The editor

- **Plain Markdown in one text field,** drawn with styles. The file is what you typed.
- **A table or picture is drawn in place of its source** until the caret goes in. Diagrams and formulas show their source until a later stage of their own.
- **Long notes.** The text's width follows the window at once in short notes. In a note over 50 KB or with more than ten drawn blocks it follows when the drag rests for 120 ms. For over 200 KB the first screenful shows first, and the rest a moment later. Both were measured and stay.
- **Wrapped list items stand under their own words** in notes up to 20 KB. In longer ones the second row starts at the left edge, as the indent costs time with each letter.
- **Several carets and spell check** come from Rune. Code, links and addresses are not spell-checked.
- **Two things differ from the approved board,** by plan 2: the settings are a sheet over the window and not a window of their own (Ruling 6), and today's note in the Journal begins with Return and not with the first letter, which goes to an input method (Ruling 8).
- **Find in the note** (⌘F) is our own bar and comes first in stage 2. Until then the list's search finds the note.
- The **tab size** comes with the settings in stage 2. Line numbers don't: the present Mac app has none, and nobody asked. Until then a tab in code is written as today.
- **The count of words** stands in the footer.

## 9. System features

All of this is stage 3, but for the menus and the notifications on the Mac. None of the rest is tried.

| Feature | How | |
|---|---|---|
| Menus | Rune's native menu bar on the Mac, one menu button elsewhere | stage 1 |
| Tray, global shortcut, Quick Capture, Spotlight | Rune | read |
| Touch ID, transcripts, text in pictures | `mac-bridge`, about 700 lines, most of it from the present app | guess |
| Notifications on the Mac | planned ahead with the system, so they come when the app is closed; our own few calls in `system/`, through Rune's Objective-C crate, as Rune shows them only now | stage 2, [plan 2](../plans/2027-01-01-rune-app-plan-2-working-day.md), Ruling 1; tried first, in our package as it is signed. A locked note's has its title and notebook, never its text or message |
| Notifications elsewhere | Rune, only while the app runs, as today | read |
| Recording | Rune | read |
| Keychain | our runtime, as now | in use today |
| PDF | pdfium | as the PDF design |
| Diagrams | Rune's own, `rune-mermaid`, in a later stage; they will look a little different. What it keeps of a source has to go when a note locks | read |
| Formulas | open, in the same later stage; what was learned is in plan 2, Ruling 10 | read |
| Printing, updates | later, not before the switch | – |

## 10. Beside the old apps

- The new app has its own id, `app.waymark.next`, until the switch; then the Mac's, `app.waymark.mac`, so that permissions stay.
- Reminders and Spotlight are off in it until the person turns them on, or everything would come twice.
- It uses the sync key the Mac app has put into the Keychain. macOS asks once. If the answer is no, sync stays locked, and the notes open all the same.
- Settings shared by the vault stay in its `settings.json`. The new app keeps what it doesn't know there.
- Releases go on with the old apps. The new one has its own build job, and no download before stage 3 is done.

## 11. What is lost

Said plainly:

- **It won't feel fully like a Mac app.** The sidebar, bars, sheets and lists are drawn by us. When macOS gets a new look, ours stays until we change it.
- **Live Text goes,** and with it selecting text inside a picture. Copying all recognised text stays.
- **The preview beside the source goes.** The text itself shows most of it.
- Some of Look Up, Writing Tools, autocorrect and dictation may go. Rune has parts of them. We haven't tried them.
- **Native window tabs go;** ours come in their place.
- **The Mac app has 698 tests around it.** Its rules are now in `app-logic` with tests of their own; the views are built again, at first with less.
- **The iPhone shares only the core from then on.** New rules are Rust; it gets them through the bridge or not at all.
- Widgets and Shortcuts actions still need Swift extensions in the package, which becomes a little harder.
- Diagrams look different, and VoiceOver, nearly free until now, is work on three systems.

What we win: one app in place of two; about 29,000 lines of front end become perhaps half (a guess); each rule once; tests in one language; no web view.

## 12. The order

| Stage | What | Ends with |
|---|---|---|
| 0, done | the trial; `app-logic` | – |
| 1, planned | the ground: one safe window for writing | the owner writes in it every day, with a copy at hand |
| 1½ | Windows and Linux: typing with their input methods, before anything else is built on it | go on, or mend first |
| 2, [planned](../plans/2027-01-01-rune-app-plan-2-working-day.md) | a full working day: find, settings, reminders that ring on the Mac, pictures, templates, Journal, links, history, sync, tabs and panes. The owner's trial without the old app begins before the last tasks | two weeks without the old app |
| 3 | the rest of the system, Quick Capture first, Vim, PDF, packages for all three | every present feature is there, or named in §11 |
| 4 | the switch, and one release later the old code goes | one app |

Each later stage gets its own plan. Two people or agents can build at once, on tasks that share no file.

Other plans for the Mac and Tauri apps that aren't built yet wait. Each is read again before it is built, for the new app only. Their core parts stay right.

## 13. The owner's decisions

| Question | Advice | If not |
|---|---|---|
| From now on only bug fixes in the old apps? | **Yes.** Each new feature there is built a third time | the move takes longer by each of them |
| A small patched copy of Rune, if a fault blocks us? | **Yes,** when we can't go around it. Its licence, MIT, allows it. A handful of patches at most; more would mean it isn't ready for us | a fault can stop us |
| Live Text and the separate preview go? | **Yes.** The Swift bridge could bring back only the recognised text | a native view over ours, with its own faults |
| The iPhone stays in SwiftUI for now? | **Yes.** Rune on the iPhone isn't tried, and nothing there hurts | another half year, a guess |
| An Apple Developer account before the switch? | **Yes.** Without it macOS warns at the first start, and asks again for the Keychain and other permissions with each version | the switch can still be made, less smoothly |

And the check of §1, which only a person can do.

## 14. Risks

| Risk | What we do |
|---|---|
| Rune changes before its first release | one pinned commit, raised as a task of its own |
| A fault there blocks us | go around it in our code; report it with a small example; patch our copy (§13) |
| It isn't kept up any more | the pinned copy still builds; the rules are in crates without it; the old apps are whole until the switch |
| Input methods on Windows and Linux | looked at right after stage 1 |
| Real use finds what tests don't | one person, one copy of the vault, before anybody else |
| Two front ends to look after for long | only bug fixes in the old ones (§13) |
| Build time and disk | a release build takes about 8 minutes, its output about 5 GB; one shared target folder |
