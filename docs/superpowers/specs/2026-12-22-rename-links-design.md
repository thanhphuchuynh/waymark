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
