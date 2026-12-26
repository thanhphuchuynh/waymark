# Update links on rename: design (short)

Status: approved 2026-12-22
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.

**Why:** backlinks match by title, so renaming a note silently breaks every `[[Old title]]` pointing at it.

**Design:**
- After a rename is finished (the title field loses focus, or you switch notes; titles save per keystroke, so the old title is the one when the field gained focus), if any note links to the old title a bar appears under the title: "N notes link to "Old". [Update Links] [Not Now]".
- Update Links rewrites `[[Old]]` → `[[New]]` in each linking note as a normal user edit (in each note's history); the bar then shows "Updated N links · Undo" for a few seconds (Undo reverts those edits).
- Not Now dismisses it for that rename.
- Settings › Editor › "When renaming a note": Ask (default) / Always update / Never.
- Matching follows backlinks (case-insensitive, outside code); `[[Note|alias]]` and `[[Note#Heading]]` are left alone.
- Renames by agents or arriving by sync never rewrite links; the MCP `update_note` reply says "N notes still link to the old title".
- Both apps; core `rename_links(old_title, new_title) -> Vec<NoteId>` on top of the backlinks `links` table, so it ships after backlinks.

**Approaches:** ask with a setting (picked; no surprise edits, Obsidian does the same) / always automatic (other notes change without warning) / never (links rot).

**Left to the builder:** bar styling, Undo mechanics, tests.

## Calls made while building

Where these differ from the text above, these win. The plan (`../plans/2026-12-25-rename-links-plan.md`, "Rulings") has the full list and reasons.

### From the plan

**What is changed**

- A link counts when its whole text is the old title; case, outer spaces and Unicode form don't matter, and code is skipped. Only the text between the brackets is replaced.
- Two titles that differ only in that way: the links still work, so nothing is asked.
- While another live note has the old title, nothing is asked or changed, also with Always update. Another note with the *new* title changes nothing.
- A link can't hold a title that is empty or has `[`, `]`, `` ` ``, `|` or a line break. Nothing is asked then, and the old title is kept for the next change: "A" → "" → "B" asks about "A".
- The renamed note's links to its own old title are changed and counted. So are links in templates. Renaming a template asks nothing.
- Notes in the Trash are not changed, and renaming one asks nothing.

**Locked and Personal notes**

- Links in locked notes are neither counted nor changed, even while unlocked. With a live locked note in the vault, the question always ends with "Locked notes aren't checked.", so it doesn't say which one links where.
- A locked note can be renamed, and the links to it change without its key: titles are not sealed.
- Personal notes are counted and changed. The new title of a Personal or locked note goes into the ordinary notes that link to it.
- An agent's rename changes no links and asks nothing. `update_note` counts only notes this agent may read.

**When it is asked**

- The old title is the one from before the first letter typed since the last answer. The rename ends when the title loses focus or another note is chosen, not when you switch apps.
- Each rename is asked about once. Unanswered, the question stays and keeps the first old title. Renaming a second note replaces it.
- The question belongs to the window you typed in. Under another note it names both titles.
- A rename by sync, by an agent or in another window asks nothing, nor does the first title of a new note.
- Update Links changes what links at that moment, to the title of that moment. The question counts notes; "Updated N links" counts links.

**Undo, history, sync**

- Each changed note gets one edit by the user, committed as `links`, which starts a version of its own. It moves the note's edit date. It doesn't accept an agent's unreviewed edits.
- Undo shows for 10 seconds and keeps what was typed since. It leaves a note alone that was locked, trashed or deleted since, or where a changed link is gone.
- Typing in every window is saved before an update. Afterwards each window with a changed note gets the new text as one undoable change.
- Two devices that rename the same note before syncing: the links hold both titles together. A link deleted elsewhere at the same time leaves its new title as plain text.
- `[[Old]]` written on another device before it learned of the rename isn't asked about.

**Apps**

- `rename_links(old_title, new_title) -> Vec<NoteId>` became `renamed`, `rename_links` and `undo_rename_links`: the core needs the note's id, and Undo needs more than ids.
- The setting is kept in the workspace document, so it syncs.

### Made during the build

- **Always update** also ends a rename when the window closes or the app quits with the cursor in the title: links left dead without a word can't be found again. **Ask** asks nothing then. Cost: closing can take a moment.
- Undo is made on a copy, compared and then merged. The number of links to the old title and the text between the titles have to fit; otherwise the note stays as it is. Cost: at times a note keeps the new title although nothing was wrong.
- When no linking note can be changed, the app says "The notes that link to it can't be changed." and the question stays. If only some can't be read, the bar counts the others.
- After an update the cursor and an open table in a changed note stay as they were, on the Mac also the place you read. On the Mac, a table whose header has a changed link, with other links changed outside it, lines up only at its next edit.
- Windows and Linux: the setting is in the new Settings › Editor, last, as on the Mac, not in the Sync panel.
- The iPhone's question and setting are paused and not in this build. It shares the Mac's code for leaving a note, so with Always update a rename there changes the links once another note is opened, and nothing says so.
- **No fix:** if another device types `Other]] and [[` in front of a title at the very moment of an update or an Undo, the result can be `[[NewOther]] and [[]]`. Both devices agree on it.
