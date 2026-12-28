# Fold, Highlight, Comment, Outline Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Mark words in five colours, write comments beside them, fold headings and lists, and jump by an outline, on the Mac and in the Windows and Linux app.

**Architecture:** A highlight is text (`==words==`), found by one expression in every app and held together by shared cases. A comment is one value in the note's Loro document, held to its first and last letter by cursors; the core works out where it stands, and the editors move it with the typing between two answers. A fold is a view of one device: a set of lines, and the rule says what is hidden under them.

**Tech Stack:** Rust (Loro 1.21, SQLite), UniFFI, SwiftUI and AppKit (TextKit 2), Tauri 2, SolidJS, CodeMirror 6, `marked`, Vitest. Nothing new to download; `@codemirror/search`, in the lock file already, becomes a direct dependency.

**Spec:** `docs/superpowers/specs/2026-12-28-note-marks-design.md`, corrected together with this plan, and `docs/superpowers/specs/2026-12-22-shared-rules.md`, which wins. Mockup, read only: `docs/design/waymark/NoteMarks.html`.

**Relies on these being in `main`,** and `main` in this branch, before the tasks named. If a name changed in a merge, use the merged one.

| From | Used here | Before |
|---|---|---|
| `mac-undo-freeze` | `fragment(at:)`, `layOutEnds`, `layOut(to:)`, `holdPlace` | every Mac editor task: 3, 7, 8, 10, 11 |
| `vim-caret` (Vim on the Mac) | `VimKeys`, `undoStep`, `startUndoStep`, `aside` | the same |
| `journal`, `pdf-highlights`, `study-cards`, `export` | if they are in: the line's date, the index version, `FoundIn::Pdf`, `cards::plain`, `lib/markdown.ts` | nothing waits for them; each task says what to do either way |

**Left out:** what the design puts under "Later": Make Card and card backs, the export switch, the iPhone's own screens. Vim's `z` keys on the Mac.

## Which tasks run at the same time

Tasks in one row share no file. Merge a row before the next. Three agents at most, one heavy command at a time.

| Row | Tasks | Files they own |
|---|---|---|
| A | **1** the rule and the core's previews · **2** highlights, Windows and Linux · **4** comments in the core | 1: the cases, `core/src/{marks,index,links,lib}.rs`. 2: `lib/{highlights,render,markdown,shortcuts}.ts`, `EditorPane.tsx`, `theme.css`, `App.tsx`. 4: `core/src/{comments,note}.rs` |
| B | **3** highlights, Mac *(waits for the Mac branches)* · **5** search, agents, bridge | 3: `WaymarkKit/{MarkdownStyle,Highlights,EditorBlocks}.swift`, `Editor/`, `Commands.swift`. 5: `core/src/{index,vault,tools,model,templates}.rs`, `ffi/src/lib.rs`, `runtime/src/lib.rs`, `FoundIn.label` |
| C | **6** comments, Windows and Linux · **7** comments, Mac *(after 3)* | 6: `app/`, `src-tauri/`. 7: `WaymarkKit/Comments.swift`, `Editor/`, `NoteDetailView.swift` |
| D | **9** the fold rule, and folding on Windows and Linux · **8** outline, Mac | 9: the cases, `app/`. 8: `WaymarkKit/{FoldRules,OutlineLines}.swift`, `NoteDetailView.swift`, `Commands.swift` |
| E | **10** the trial of hiding on the Mac, then **11** folding there | `WaymarkKit/`, `Editor/`, `NoteDetailView.swift` |
| F | **12** docs and the whole check | `README.md`, `docs/`, `HelpWindow.swift` |
| later | **13** iPhone: waits for the iPhone | `apple/WaymarkPhone/` |

- Task 1 commits its two case files first; 2 and 3 start from that commit. Task 9 does the same with `folds.json`, and 8 starts from it.
- **Windows and Linux never wait for the Mac:** 1, 2, 4, 5, 6, 9 can be done and released in this order while 3, 7, 8, 10, 11 wait. `App.tsx`, `EditorPane.tsx` and `shortcuts.ts` belong to one task at a time: 2, then 6, then 9. `StyledEditor.swift` and `MarkdownTextView.swift`: 3, 7, 8, 11.
- **What can ship alone:** after 1 and 2 highlights on Windows and Linux, after 3 on the Mac; after 5 and 6 comments; 8 at any time after 3. If Task 10 fails, all but the Mac's folding ships.

## What the trial with cursors showed

Loro 1.21.1, a text of 53 letters with a comment on "plays a key role", then one of 1 MB. Every case was tried again after a snapshot was written and loaded: always the same answer. Two devices, in both orders of sync: always the same answer on both.

| What happened | What the two cursors give |
|---|---|
| Typing before the first or after the last letter | the words, without what was typed |
| Typing inside; deleting inside; deleting inside and undo | the words with it; what is left; the words |
| The end deleted, then something typed there, or undo | the words with it: "plays a key part" |
| **The start deleted, then undo** | **only "a key role":** the new letters come in before the place that is remembered |
| All deleted | both cursors at one place: gone |
| **All deleted, then undo** | **gone.** Both stand just after the new letters |
| The whole text replaced and put back, a cut and paste, a restored version | gone, at a place that means nothing |
| An agent rewords the sentence | gone, or a scrap where old and new share letters ("portant" of "important") |
| The history cut short (the core never does that) | a deleted letter gives an error, a living one still works |

- **The side a cursor takes makes no difference:** it is held to a letter, and the side only matters between letters. What counts is that the end is held to the *last* letter, not to the place after it.
- A wrong peer, a number too high, an id from the title or a deleted one from another map gives an error, never a crash. **A cursor for the title's text resolves without an error,** so its container must be checked, and so must that it has an id. Bytes that are no cursor are refused.
- A cursor taken in a fork at an older version is right in the current text.
- **Cost** in 1 MB with 20,000 scattered edits: 1,000 cursors on living letters 25 to 37 ms; one on a deleted letter 0.1 to 3 ms, 9 ms the first time after loading. Far too much for each key.

So cursors alone don't do what the design says after an undo. Ruling 9 adds what does; it was tried on the same cases and on twins, with the results its table gives.

## Rulings

Decisions made without asking, each with what it costs. Task 12 adds any made during the build.

**Highlights**

1. **One expression, the same letters in TypeScript (flags `gu`) and Swift** (`NSRegularExpression`), run on one line at a time:
   ```
   (?<![\p{L}\p{M}\p{N}=\\])==(?![\s=])(🟢|🔵|🔴|🟣)?(?!\s)((?:(?!==)[^\n\r])*?[^\s=])==(?![\p{L}\p{M}\p{N}=])
   ```
   Both gave the same matches for 26 lines, with accents, emoji and Japanese among them. Group 1 is the dot, group 2 the words. `==🟢==` is the word 🟢 in yellow. `\==a==` is no highlight: what is escaped is read as it is. The core has no such expression (Rust's `regex` can't look behind) and gets a scanner of about 40 lines, held to the same cases. *Cost:* three places to keep alike; the cases do that.
2. **What must not count is covered first.** Before the search of ruling 1 five expressions run on the line, in this order, each on what the one before left. Every UTF-16 unit of every whole match becomes `U+FFFC`, one for one, so places stay the same. TypeScript (`gu`) and `NSRegularExpression` take the same letters:
   1. Inline code, as the styler reads it, not as Markdown does:
      ```
      (`+)(.+?)\1
      ```
   2. The address of a link: after `](` up to a space or a `)` that closes it, brackets one deep; an unclosed `(` ends it, and no closing `)` is needed:
      ```
      (?<=\]\()(?:[^\s()]|\([^\s()]*\))*
      ```
   3. A bare address from its `://` (the scheme stays) to the next space, less a final `==` with only punctuation after it, so `==see https://x.dev==.` works:
      ```
      (?<=[A-Za-z0-9+.-]):\/\/(?:(?!==[^\p{L}\p{M}\p{N}=\s]*(?!\S))\S)*
      ```
   4. The inside of a `[[link]]`:
      ```
      (?<=\[\[)[^\[\]\n]+(?=\]\])
      ```
   5. A formula:
      ```
      (?<![\\$\p{L}\p{M}\p{N}])\$(?=[^\s$])((?:\\.|[^\\$\n])+?)(?<!\s)\$(?![\p{L}\p{M}\p{N}${(]|_[\p{L}\p{N}_])
      ```
   Marks in covered text neither open nor close, and code may stand inside highlighted words. Not searched at all: fenced code (at most 3 spaces before it, closed by a bare line of the same sign, at least as long); a `$$` block (`BLOCK_MATH` of `lib/render.ts`); front matter as the importer reads it (`---` first, `---` or `...` closes, keys with their values or blank lines between: else `---` is a rule). The preview has no front matter of its own, so it skips it itself. In a table each cell is searched alone, split at every `|` without a `\`, inside code too. *Cost:* the core knows no tables, so a preview can leave out marks around a `|`.
3. **Shared cases stand in `app/src/test/cases/`,** as for tables and formulas, and Rust reads them there too: `highlights.json` and `highlight-commands.json`.
4. **In the preview (`marked`) a highlight is an inline extension** that asks the finder about the masked line, with the character before taken from the last token, as `inlineMath` does. The words are read again as Markdown inside. Bold around it and in it both work; `==a **b== c**` makes the highlight and leaves the stars. A line of only `=` is never a highlight, so a heading underlined with `=====` stays one in the preview, and plain text on the Mac.
5. **Making one never writes marks that won't show.** The selection grows to whole words, where a word is an unbroken run of letters, digits and accents, with a `'` or `’` that stands between two letters; then to the whole of any bold, italic, strikethrough, code, formula or link it cuts through. Spaces at its ends are left out. A task's `@date` at either end stays outside, or the task would lose its date; on a line that is no task it is text. For yellow, dot emojis the words begin with that would be read as the colour stay outside (`🟢==go==`; `==🟢 go==` reads right and takes it in). Rules (`---`, `***`, `___`), front matter and lines of only pictures or recordings stay as they are, and so do fences, `$$` blocks and lines under a heading made of `=`. Each line is then checked: **the chosen words show in the chosen colour, and every other highlight of the line still shows**; else that line stays as it was (words with `==` in them; a selection that touches a highlight without sharing a letter, as `, b` in `==a==, b`; `(b)` after an unclosed `==a-`). If no line is left, the app beeps and VoiceOver says "These words can't be highlighted." *Cost:* in Japanese, Chinese or Thai, without spaces, the whole run up to the next sign is marked.
6. **Without a selection** the word under the cursor is taken, one the cursor only touches too. The words stay selected afterwards, without the marks, so the same command takes it away again; over several lines from the first line's words to the last one's. Over several lines it takes away only if all words **that could be marked** have that colour already, else all get it: lines that stay as they are don't count. A selection that overlaps a highlight joins it, in the same colour too. With the cursor or selection inside a highlight, the whole highlight changes or goes. Remove Highlight takes every highlight the selection shares a letter with, whole; with none it does nothing and says nothing. Afterwards the words of the selection and of those highlights are selected. All of it is one undo step.
7. **Titles aren't touched.** They are plain text everywhere today, bold marks included. *List previews, excerpts of links and mentions, and the journal's rows* leave marks and dots out. They are left out where the text is shown, not when the index is written: the index keeps the note's text to the letter, as a damaged note is recovered from it. The preview is stripped as it is stored; an excerpt is stripped on whole lines before it is cut to its length, so no half of a mark stays. Search finds the words beside marks, as `=` separates words and the four dots are separators of the search table's tokenizer. *Cost:* a search for a dot alone finds nothing; a mention with a mark inside it (`==key== role`) isn't listed; and until Task 5 builds the index anew, a note that isn't touched keeps its old preview, and in an index made before this a word right after 🟢 or 🟣 isn't found.
8. **On the Mac the marks and dot take no room unless the cursor or selection touches the highlight,** the way a closed formula does it. Bold doesn't hide its marks on the Mac, so the design's comparison was wrong, its wish wasn't. *Cost:* the rest of the line moves a little when the cursor comes in. Colours are those of the PDFs in light and the mockup's lighter ones in dark.

**Known limits of highlights**

- The core and the editors search code that only the preview knows (indented code, a fence in a quote or in a numbered list), so preview and editor can differ there.
- `\\==a==`, a highlight after an escaped backslash, is none: the look-behind sees one `\`.
- A lone carriage return inside a line doesn't end it for the core, as it does for the expression (files with old Mac line ends).
- The three engines' Unicode tables differ on some newer accents, on Apple's private characters and, for spaces, on U+0085 and U+FEFF; none matter for Vietnamese, English or Japanese.
- The title of a link's address, `[a](x "==t==")`, is searched, though the preview shows a tooltip there.
- An address that ends in `==` (base64) can close a highlight opened before it.

**Where a comment stands**

9. **The range is from the start cursor to the end cursor, with the last letter.** `Side::Middle` for both. If a letter is gone its cursor gives the place where it was. Then, in this order, and nothing is written:

   | | Shown on | For |
   |---|---|---|
   | a | the range, if the quote stands in it; only the quote, if the last letter is gone and it stands there once | all normal cases, words typed inside too |
   | b | the one place where the quote stands *and covers what is left* (`o.start ≤ from`, `to ≤ o.end`, `o.start < to`), if they came into the note after one of the comment's own letters had gone | undo of the start or of all |
   | c | what is left, without spaces at its ends, if it shares a letter or digit with the quote (any sign, if the quote has neither) | words changed or partly deleted |
   | d | the one place in the note where the quote stands, if `once` and if they came into the note after one of the comment's own letters had gone | cut and paste, restored versions, an agent's rewrite |
   | e | nowhere: it waits | |

   **With the last letter gone the comment ends with its words,** not with all that is written on: what is left ends at the first character that is no letter or digit, after as many characters as the quote has and after the last of its own letters. **With the first letter gone, letters and digits typed right before what is left belong to it** if they are newer than the comment: "paris" → "Paris", "hte" → "the", "dang" → "đang".

   **Words found again (b and d) take the comment only if they came into the note after one of the comment's own letters had gone**, as with an undo, a paste after a cut and a restored version; so an edit in several places, a restored version and an agent's rewrite write all deletions before what is new. Each new letter of theirs must have been typed by a device that had seen that loss.

   *Cost:* after an agent's rewrite a comment can stand on a scrap; Edit and Put on Selected Words are there for that. Copy, paste, then delete the original: it waits. So it does when another device wrote the same words without having seen the loss.
10. **`once: true` is stored when the words stood nowhere else in the note as the comment was written or last put.** Without it a comment on one of two "cat"s would jump to the other when its own is deleted, which the design forbids. `once` alone isn't enough: the same words written elsewhere later don't get the comment either, unless they came into the note after one of the comment's own letters had gone (ruling 9). Without `once` the note isn't searched. *Cost:* such a comment waits after a cut and paste, and after an undo of more than its words.
11. **One comment is one plain value** in the root map `comments`, not a map of its own as a PDF's highlight: `id` → `{start, end: bytes, quote, text, created_at, changed_at, once, version}` or `{created_at, changed_at, deleted: true}`. Loro then takes one side as a whole when two devices change it at once; with a map of its own the text could come from one and the place from the other. **`version` is the note's version in which the words were chosen** (frontiers in hex, as the history has them), written anew when it is put on other words and not when it is edited. Rules b and d never take words whose letters were all there in that version: they are others that look the same, as the first "cat" of "cat cat" when " cat" is deleted. Newer ones only as ruling 9 says. If it can't be read, isn't in this note's history or is over 2,000 characters long, b and d find nothing. Fields this version doesn't know are written back as they were. Ids are 12 hex digits from `new_key()`. *Cost:* each change stores the comment again; and an edit made after a deletion on another device can bring it back.
12. **From sync only what holds up is read.** The id, both cursors (`encode()` gives the same bytes, an id is there, the container is `body`), quote and text of 1 to 10,000 characters, times that are numbers. Anything else is skipped and kept. A cursor that errors counts as gone at the end of the text, and b to e go on. At most 2,000 comments of a note are read, oldest first. More than 10,000 characters are refused when writing, not cut.

**Comments in the apps**

13. **The apps never ask the core at a key press.** `comments(id)` gives all with `from` and `to` in UTF-16 of the text as saved. The editor then moves them itself: a change before moves both, one inside moves the end, at the edges it stays outside; a range that becomes empty shows nothing. It asks again after loading, after a comment changed, after a change from elsewhere, undo and redo, and 300 ms after the last key. An answer counts only if no letter was typed since the question and all typing was sent before it; else it asks again after the next pause. The core's lock is held for one answer: under 60 ms for 500 comments in 1 MB with all their letters there. **For letters that are gone an answer takes about 250 ms at most** (Loro goes through all edits since, for each; under 500 ms in the worst case). Comments there was no time for have no place in it, never a wrong one, and the answer says `unfinished`: the app then asks again after 1 s, and shows those that have no place as they were before, not as gone. The next answer begins with those that waited longest; while the note hasn't changed, the last answer is kept and only they are looked for. Places are never stored, so two devices can differ in this for a while. *Cost:* undoing a deletion of commented words shows the underline a moment later; hundreds of comments on deleted words in a very long note take minutes.
14. **Gone words are only called gone by the core,** so nothing jumps to the top while a word is being retyped.
15. **⌘Z brings back a deleted comment** through the editor's own undo list: an effect with `invertedEffects` in CodeMirror, `registerUndo` in the text view's manager on the Mac, each a step of its own. Redo deletes it again. After Delete the keyboard goes to the text; in the Comments tab Ctrl+Z goes to the editor. A note that is locked or closed has no such list any more. Writing, editing and Put on Selected Words aren't in the list. *Cost:* a mistyped edit of a comment can't be undone once saved.
16. **What was written in a field that is still open isn't lost:** leaving the note, closing the window and quitting save it like ⌘Return if it isn't empty. Locking saves it first, as typing is sent first. If the note was locked or trashed elsewhere meanwhile, the field stays with "This note can't be changed now." and Copy.
17. **Where a comment is shown.** Mac: cards need 240 pt at the right of the text. Notes with comments may move the text left for that, never closer than 28 pt to the window's edge; the inset is the same on both sides, so only the origin moves. That needs about 850 pt for the narrow line width and 930 for the wide one; below, and at full width, the words open the card in a popover. *Cost:* the text moves when the first comment is saved, once. The preview on Windows and Linux shows no underline.
18. **Commands are off** where the text can't be typed in: version history, the Trash, a locked note's placeholder. Comments can still be read in the Trash.
19. **The rebuilt index is the last big wait of this feature:** Task 5 raises its version to one more than `main` has. *Cost:* the first start after the update reads every note once.

**Folding**

20. **The rule, in every app,** held to `folds.json`. A heading is `#` to `######` and a space, as the outline has it; lines underlined with `===` aren't. An item starts with `-`, `*`, `+`, `1.` or `1)`; its indentation is counted in columns, a tab going to the next multiple of 4. A fence that starts inside is taken whole. Blank lines at the end stay visible, so the next heading keeps its distance. The number counts hidden lines that have text: "1 line", "4 lines", "4 lines · 1 comment", "2 lines · 3 comments".
21. **Windows and Linux: a field of our own, not the package's folding.** `@codemirror/language` 6.13 was read for this. A fold service can only add: where it says no, the Markdown language's own rules still offer code, quotes and blank ends. A fold doesn't grow when a line is added under it. A Backspace after a fold joins the next line to hidden text. And its commands fold what is around the cursor. So `basicSetup`, which brings its gutter and keys, is replaced by its other parts, and `lib/folds.ts` keeps a set of line starts, moved with each change; what is hidden follows from the rule. *Cost:* about 200 lines here instead of there.
22. **Vim on Windows and Linux:** the Vim package has none of the five keys, so `za`, `zo`, `zc`, `zM`, `zR` are defined with `defineAction` and `mapCommand`. `j` and `k` step over a fold; every other motion that ends inside opens it. `dd` on a folded line deletes that line and shows the rest, where Vim deletes all: hidden text never goes unseen. On the Mac `j` and `k` do the same; its `z` keys still say "Not a Vim key here".
23. **What makes hidden text show:** a jump (Find, search, link, task, comment, outline, undo, redo), and any change by the person that touches the first hidden character or the one after the last. The arrow keys, a click and `j`/`k` go to the nearest visible line instead: down and right to the one after, up and left to the first line's end. Return at the end of a folded line puts the new line after the hidden ones, with the bullet of the folded item.
24. **Remembered:** Mac `UserDefaults["noteFolds"]`, Windows and Linux `localStorage["waymark.folds"]`: `{id: {opened, lines: [{text, n}]}}`, the text without outer spaces and at most 200 characters, `n` the how-manieth line with it; 500 notes, the one opened longest ago goes first. It is written 1 s after a change of folds and on leaving the note. Outer and inner folds are kept apart. **A locked note's folds are only in memory,** and gone when it locks. When a note is locked, trashed for good or arrives locked by sync, its entry is deleted, at the next start too. Both panes and both windows of a note fold on their own; the last one written is remembered.
25. **On the Mac one of two ways, decided by a trial with numbers (Task 10),** before any other line of it is written. **A, lines with no height:** what `EditorBlocks.hide` already does for a table's rule line and the source of a closed diagram: tiny clear type and a line height of 0.01 pt. It is attributes only, and those never confused TextKit in the work on issue #1. **B, lines left out:** the content storage's delegate answers `false` for `shouldEnumerateTextElement`. A is tried first, and taken if it passes; B only if A fails. If neither passes, Tasks 1 to 9 ship, the Mac gets no folding, and the numbers go to the person before anything else is tried.

**The outline**

26. It has the headings of ruling 20. The lines stand at the right, left of the scroller and right of the cards. The current one is the last heading at or above the window's top. No more lines than fit at 6 pt each: with more headings, the lowest levels go first, then every second one. The list always has all.

## Who can see a comment

| Path | What happens | Test in |
|---|---|---|
| Index, search | a column `comments` of its own; label "Found in a comment", and the matching part as preview. The normal list preview never has any | 5 |
| Locked note | inside the sealed document; the index row is emptied and scrubbed as today, `comments` with it. While unlocked it isn't indexed either | 5 |
| An older Waymark locks the note | it seals the whole document, so the comments go in and come back out | 5 |
| Agents, AI assistant | `read_note` ends with the section of ruling 27. A note they may not read is refused before that | 5 |
| Their write-back | the section is cut off a text that comes back | 5 |
| Export folder, `export_markdown`, one-off export, copying text | only the body | 5 |
| Spotlight, backlinks, mentions, journal, cards, link updates | read the body or the list preview: nothing to do but the test | 5 |
| Version history | comments make no version and restoring leaves them | 4 |
| Templates, Duplicate, quick capture | make a note from text | 5 |
| Error messages and logs | name the note's id at most | 4 |
| Fold memory | lines of the text, never of a comment, none of a locked note | 9, 11 |
| A deleted comment | its entry has no words, but the note's history keeps the old value as it keeps deleted text. The README says so | 12 |

27. **The agents' section** starts with two fixed lines and is made last, after recordings and pictures:
    ```
    ## Comments
    (Written beside the text by the person. Not part of the note: leave it out when you write the note back.)
    ```
    then `- "plays a key role": is very important`, line breaks in a comment indented by two spaces; for gone words `- (these words are gone) "…": …`. `update_note` cuts at those two lines if they stand together in what was sent and not in the note's own text; comparing the whole section, as for transcripts, would put comments into the text as soon as one had changed in between.

## With an older Waymark on another device

- It shows `==` and dots as text, keeps `comments` untouched, also through locking, and its search doesn't find them.
- An older build that writes to the same index file leaves the new column `has_comments` empty, and the next open reads that note again.
- The iPhone, until Task 13, is such a device, except that its search does find comments.

## Global Constraints

- Floors: macOS 15, iOS 18. Offsets that cross into Swift or TypeScript are UTF-16. The editor of the Tauri app counts a Windows line end as one character, the core as two: ranges are turned over in both directions as `toTextChanges` does.
- **The Mac editor's rules** (issue #1): a line by height only through `fragment(at:)`, never `textLayoutFragment(for:)` with a point; `holdPlace` before lines change their height; the ends of a change laid out first (`shouldChangeText` does it); changes of the text only through `applyCommand` and `undoStep`. Read the comments in `LinePlace.swift` before the first line. Nothing runs while text is being composed (`hasMarkedText()`, `view.composing`).
- **Cost:** typing in 5,000 lines with 500 highlights, 500 comments and 50 folds costs at most 2 ms more a key in a release build on the Mac, and at most 2 ms in the Tauri app, than without. `foldsOf` on 1 MB under 10 ms, once a change.
- Colours, light · dark: yellow `#ffe066aa` · `#ffe0663d`, green `#8ce99a99` · `#8ce99a38`, blue `#74c0fc88` · `#74c0fc3d`, pink `#faa2c188` · `#faa2c140`, purple `#d0bfff99` · `#d0bfff40`; dots in the bar `#e8b400` `#2fb344` `#2f86d6` `#e64980` `#7950f2`; a comment's underline 2 pt `#d39b00`.
- Exact copy:
  - "Yellow" "Green" "Blue" "Pink" "Purple"; menu "Highlight" with these, "Remove Highlight"; "Comment…"; "These words can't be highlighted."; VoiceOver "green highlight".
  - "Comment" (field) · "Save" · "Cancel" · "Edit" · "Delete" · "Put on Selected Words" · "Drop this comment?" "Drop" "Keep Writing" · "Just now", else the date as in the notes list · "These words are gone" · "Found in a comment" · "Comments" (tab) · "1 comment in this note" · "Select words and press Ctrl+Alt+M." (empty tab) · "A comment can have 10,000 characters." · "This note can't be changed now."
  - "Fold", "Unfold", "Fold All", "Unfold All", "Outline"; VoiceOver on a triangle "Fold" or "Unfold", with "Words, 10 lines hidden".
- Shortcuts, Mac · Windows and Linux: highlight ⇧⌘H · Ctrl+Shift+H; comment ⌥⌘M · Ctrl+Alt+M; fold or unfold ⌥⌘. · Ctrl+Alt+.; fold all ⌥⌘← · Ctrl+Alt+[; unfold all ⇧⌥⌘← · Ctrl+Alt+]. In `lib/shortcuts.ts` with a note where AltGr types the same sign, as its other entries have.
- Tests use temporary vaults and `set_now_for_tests`, never the person's vault, keychain or clipboard. The Mac app is checked only as a copy with its own bundle id and `--data-dir`.
- After adding Swift files: `xcodegen --spec apple/project.yml --quiet`. `apple/scripts/build-core.sh` regenerates `waymark_core_ffi.swift`: commit it with the change of the FFI. After `lib/markdown.ts` changed (if `export` is in): `apple/scripts/build-render-js.sh`.
- Before each commit the checks for what was touched: **Rust** `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`; **Mac** `apple/scripts/build-core.sh && swift test --no-parallel --package-path apple/WaymarkKit && xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark build -quiet`; **iPhone, that it still builds,** after any change in WaymarkKit or the FFI: `apple/scripts/build-core.sh --ios && xcodebuild -project apple/Waymark.xcodeproj -scheme WaymarkPhone -destination 'generic/platform=iOS Simulator' build -quiet`; **Tauri** `pnpm --dir app test && pnpm --dir app build`.
- Every commit ends only with `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.

## Review Focus

1. **A comment on the wrong words:** twins, undo, an agent's rewrite, two devices, an answer of the core that is older than the last letter. Tasks 4, 6, 7.
2. **A comment where it mustn't be:** the index file and preferences after locking, the text of a note after an agent's round trip. Tasks 5, 11.
3. **Text changed unseen:** deleting, joining, Return, Tab, moving lines and `dd` at a fold's edge; a change from elsewhere inside one. Tasks 9, 11.
4. **The Mac's editor:** freezes, lines on one another, a jump of the cursor's line. Tasks 3, 7, 10, 11.
5. **A highlight in one app and not in another,** and code or formulas with `==` in them. Tasks 1, 2, 3.

---

### Task 1: The rule for highlights, and the core's previews

**Files:** Create `app/src/test/cases/highlights.json`, `highlight-commands.json`, `crates/core/src/marks.rs`. Modify `core/src/lib.rs`, `index.rs` (`upsert`), and, if they are in `main`: `journal.rs` (a row's text), `cards.rs` (`plain`).

**Interfaces:**
```rust
// marks.rs, byte ranges
pub(crate) struct Mark { pub whole: Range<usize>, pub words: Range<usize> /* without the dot */ }
pub(crate) fn highlights(line: &str) -> Vec<Mark>;
/// The body without marks and dots, everything else as it is. Borrowed if there is none.
pub(crate) fn without_marks(body: &str) -> Cow<'_, str>;
/// The same, and where `at` of the body is in it: for an excerpt.
pub(crate) fn cut(body: &str, at: Range<usize>) -> (Cow<'_, str>, Range<usize>);
```

- [ ] **Step 1: Write the cases and commit them.** `highlights.json`: `[{name, text, found: [{from, to, dot, words}], plain, tables?}]`, UTF-16. The design's rule each way: the lines of the plan's trial (yellow, each dot, `==🟢==`, a space inside each end, a letter or digit or `=` outside each end, `a == b == c`, `===a===`, `==a=b==`, two in a line, decomposed accents, `==日本==。`, over two lines); code with `==` in it inside and across an end; a formula, `$$` block, `[[a==b==c]]`, address with `==`; a highlight in a link's label, in bold, around bold; fences closed and open; front matter; `text\n=====`; table cells (`tables: true`: the core skips these); 10,000 times `==a ` in one line. `highlight-commands.json`: `[{name, text, selection: [from, to], colour, result, after: [from, to]} | {…, refused: true}]`: rulings 5 and 6 one by one, bullets, numbers, boxes, `#`, `>`, blank lines, fences, table rows with each cell marked alone, `@2026-12-26` at each end.
- [ ] **Step 2: Failing tests** in `marks.rs`: `finds_what_the_cases_say`, `leaves_the_marks_out`, `a_long_line_is_read_in_time` (1 MB of `==a ` under 50 ms). In `tests/search.rs`: `a_preview_has_no_marks`; `highlighted_words_are_found` (`"key role"` in `plays a ==🟢key== role`); a `[[link]]` inside a highlight is still a backlink. If cards are in: `a_highlight_keeps_a_cards_progress`.
- [ ] **Step 3:** `cargo test -p waymark-core marks` and `--test search`. Expected: FAIL.
- [ ] **Step 4: Implement.** `prose_lines` and `code_spans` give what is code; the formula rule is the shared one (`INLINE_MATH` in `lib/render.ts`), or the helper of `cards.rs` if it is in. The index keeps the body to the letter; `Index::upsert` shortens `without_marks(body)` for the preview, `backlink` takes its excerpt through `cut`, and the search table's tokenizer has the four dots as `separators`. Nothing in the vault changes. No new index version.
- [ ] **Step 5:** Rust checks. **Commit** `feat(core): what a highlight is, and previews without its marks`.

### Task 2: Highlights on Windows and Linux

**Files:** Create `app/src/lib/highlights.ts`, `highlights.test.ts`. Modify `lib/render.ts` (`lib/markdown.ts` if `export` is in), `EditorPane.tsx`, `theme.css`, `lib/shortcuts.ts`, `App.tsx` (palette: the five colours, Remove Highlight), `vimHelp.ts` only if its list names formatting.

**Interfaces:** from Task 1 the cases.
```ts
export type Colour = 'yellow' | 'green' | 'blue' | 'pink' | 'purple'
export type Highlight = { from: number; to: number; words: [number, number]; colour: Colour }
export function highlightsIn(text: string): Highlight[]
export function highlightCommand(text: string, from: number, to: number, colour: Colour | null): { changes: Change[]; selection: [number, number] } | null
export const highlighting: Extension            // the background, and the bar
export const lastColour: { get(): Colour; set(c: Colour): void }   // localStorage 'waymark.highlight'
```

- [ ] **Step 1: Failing tests.** Both case files. `render.test.ts`: each colour gives `<mark class="hl-green">`, the words read as Markdown, `x**==a==**`, a setext heading stays, `<mark onclick>` in a note is cleaned as before. `EditorPane.test.tsx`: the background follows typing without a new search of the whole text; after a mouse selection the bar is there with its names, and not after keys, while composing, in the preview or with an empty selection; typing, scrolling and Esc close it; a colour is one undo step and the words stay selected; the last colour is used by Ctrl+Shift+H in the other pane too; `role="toolbar"`, reachable by Tab.
- [ ] **Step 2:** `pnpm --dir app test -- highlights render EditorPane shortcuts`. Expected: FAIL.
- [ ] **Step 3: Implement.** Decorations for the visible lines; what a fence or formula is comes from one pass per change, kept for the document. The bar is CodeMirror's `showTooltip` above the selection, set on `mouseup`. The Comment button comes with Task 6; until then the bar has five dots.
- [ ] **Step 4:** Tauri checks, and look at light and dark. **Commit** `feat(tauri): highlights in five colours`.

### Task 3: Highlights on the Mac

**Waits for:** 1; `mac-undo-freeze` and `vim-caret` in `main`.

**Files:** Create `WaymarkKit/Highlights.swift`, `apple/Waymark/Editor/SelectionBar.swift`, `Tests/WaymarkKitTests/HighlightTests.swift`. Modify `MarkdownStyle.swift` (`RX`, `MDStyle.highlight(HighlightColour)`, `inlineRuns` after `taken` and formulas), `EditorBlocks.swift`, both themes, `StyledEditor.swift`, `MarkdownTextView.swift` (menu), `Commands.swift`.

**Interfaces:**
```swift
public enum HighlightColour: String, CaseIterable, Sendable { case yellow, green, blue, pink, purple }
public struct Highlight: Equatable { public let range: NSRange, words: NSRange, colour: HighlightColour }
public func highlights(in line: String) -> [Highlight]
public func highlightCommand(_ text: String, _ selection: NSRange, _ colour: HighlightColour?) -> TextCommand?
```

- [ ] **Step 1: Failing tests:** both case files, found as `TableCommandTests` finds its own; `marksHideUntilTheCaretTouches`: at each edge, inside, with a selection over part of it, in a table cell and a list item; `typingInsideKeepsTheRest`; `undoIsOneStep`, with Vim on too; `voiceOverHearsTheColour` (`.accessibilityCustomText`); `thePhoneShowsPlainText`.
- [ ] **Step 2:** `swift test --no-parallel --package-path apple/WaymarkKit --filter Highlight`. Expected: FAIL.
- [ ] **Step 3: Implement.** The colour is `.backgroundColor` on the words. `EditorBlocks.select` names a line whose highlight the caret comes to or leaves, as for a formula. The selection must stay visible over a colour: if the background hides it, `MarkdownFragment` draws the colour below the selection instead. The bar is a subview of the clip view, never key, placed over the selection or under it near the top; it comes from `mouseUp` when text is selected. `PhoneTheme` gives `.highlight` no look.
- [ ] **Step 4:** Mac and iPhone checks. In a copy, a debug build: the freeze sequences of `LaidOutTests` and held ⌘Z in a note of 5,000 lines with 500 highlights; step time within 10% of `main`. **Commit** `feat(mac): highlights in five colours`.

### Task 4: Comments in the core

**Files:** Create `crates/core/src/comments.rs`, `crates/core/tests/comments.rs`. Modify `lib.rs`, `note.rs` (only what must become `pub(crate)`).

**Interfaces:**
```rust
pub struct Comment { pub id: String, /** UTF-16 in the text of `Comments::version`; `None`: the words are gone. */ pub at: Option<(u32, u32)>,
    pub quote: String, pub text: String, pub created_at: i64, pub changed_at: i64 }
pub struct Comments { pub version: String, pub comments: Vec<Comment>, pub unfinished: bool }   // by place, gone ones first
/// What `put_back_comment` needs; the apps don't look inside.
pub struct DeletedComment { pub id: String, pub value: String }
impl Vault {
    pub fn comments(&mut self, id: &str) -> Result<Comments>;
    /// `base`: the version of the text that `from..to` was chosen in.
    pub fn add_comment(&mut self, id: &str, base: Option<&str>, from: u32, to: u32, text: &str) -> Result<Comment>;
    pub fn edit_comment(&mut self, id: &str, comment: &str, text: &str) -> Result<Comment>;
    pub fn place_comment(&mut self, id: &str, comment: &str, base: Option<&str>, from: u32, to: u32) -> Result<Comment>;
    pub fn delete_comment(&mut self, id: &str, comment: &str) -> Result<DeletedComment>;
    pub fn put_back_comment(&mut self, id: &str, deleted: &DeletedComment) -> Result<Comment>;
}
```

- [ ] **Step 1: Failing tests.**
  - `follows_the_text`: every row of the trial's table and of ruling 9's, each again after save and load; "cat" twice: deleted, undone, its sentence undone; "cat cat" with the first deleted.
  - `two_devices_agree`: type inside, delete, delete and type, both orders; one edits the text while the other puts it elsewhere: one side whole; delete against edit.
  - `places_are_utf16`: emoji before and in the words, `\r\n`, decomposed accents.
  - `a_comment_on_an_older_version`: chosen in `base`, with another device's typing since.
  - `hostile_entries_are_skipped_and_kept`: each thing in ruling 12, written with `loro` directly; the title's cursor; 2,001 entries; an unknown field survives an edit.
  - `limits`: 10,000 characters each, one more is refused, only spaces is refused, a range backwards, past the end, inside an emoji.
  - `is_not_a_version`: history and `restore_version` leave comments; the edited time moves; the agent's mark stays; typing from before the comment still lands.
  - `delete_and_put_back`: no words in the current value; put back after the words went; put back when it is there: refused quietly.
  - `errors_say_nothing_of_the_text`.
  - `#[ignore] five_hundred_in_a_megabyte`: under 60 ms with all words there, under 1 s with all gone.
- [ ] **Step 2:** `cargo test -p waymark-core --test comments`. Expected: FAIL.
- [ ] **Step 3: Implement.** As in `pdf.rs`: value, `fields().touch(now)`, commit, `self.touch(id)`. Cursors come from `get_cursor` on the fork at `base`. All places are turned into UTF-16 in one pass over the text. The search for a quote runs only for comments that rule a doesn't settle.
- [ ] **Step 4:** Rust checks, and the ignored test in release, its times in the commit message. **Commit** `feat(core): comments on the words of a note`.

### Task 5: Search, agents and the bridge

**Files:** Modify `core/src/{index,vault,model,tools,templates}.rs`, `ffi/src/lib.rs`, `runtime/src/lib.rs`, `waymark_core_ffi.swift`, `WaymarkKit/ImageViewerModel.swift` (`FoundIn.label`). Test: `tests/{comments,lock,search,tools,export}.rs`, `ffi/tests/session.rs`, `SpotlightTests.swift`.

**Interfaces:** `FoundIn::Comment`; the six calls of Task 4 on `Session` with the same names, `at` as two `u32?`: `from`, `to`.

- [ ] **Step 1: Failing tests,** one for each row of "Who can see a comment", by looking for the comment's word in every file of the vault folder but the note's own. Also `found_in_a_comment` with a word that is in the text too (no label); Trash and Personal as for the text; `an_agents_round_trip`: read, change a line, a comment changes meanwhile, write back: the comment isn't in the text; the same without the change; a note that has the two lines itself; `read_note` on a hidden note; an older build's row is read again; the schema's hash goes with the version; `the_index_fills_from_old_notes`.
- [ ] **Step 2:** `cargo test -p waymark-core --test comments --test lock --test tools`. Expected: FAIL.
- [ ] **Step 3: Implement.** `notes_fts` gets the column `comments`, `notes` gets `has_comments`; the version is one more than `main`'s. `index_note` passes the texts of comments that aren't deleted, not their quotes. The tool's description names the section.
- [ ] **Step 4:** Rust, Mac and iPhone checks; the first open of a generated vault of 10,000 notes, before and after, in the commit message: at most a tenth longer. **Commit** `feat(core): comments in search and for agents`.

### Task 6: Comments on Windows and Linux

**Files:** Create `app/src/lib/comments.ts`, `components/CommentsTab.tsx`, their tests. Modify `src-tauri/src/{commands,lib}.rs`, `tests/ipc.rs`, `api.ts`, `test/fakeVault.ts`, `EditorPane.tsx`, `InfoPanel.tsx`, `App.tsx`, `Palette.tsx` (the label), `lib/{highlights,shortcuts}.ts`, `theme.css`.

**Interfaces:** `api.comments(id)`, `addComment(id, base, from, to, text)`, `editComment`, `placeComment`, `deleteComment`, `putBackComment`; `commentsField: StateField<Placed[]>`, `COMMENTS_EVENT` from the pane to the tab, `COMMENT_EVENT` back (go to, delete, place).

- [ ] **Step 1: Failing tests.** `comments.test.ts`: ruling 13's rule for a change before, at each edge, inside, over an edge, over all, with one from the other pane; `an old answer is dropped`; twenty letters ask once; an undo asks; a note with `\r\n`. `CommentsTab.test.tsx`: order, gone ones first with the words struck through, empty tab, addresses open as links in the preview do, `javascript:` stays text; `Edit`, `Delete`, `Put on Selected Words` off without a selection. `App.test.tsx`: Ctrl+Alt+M opens the tab with a field and the words, Ctrl+Return saves, Esc drops and asks after a line; a card's click selects the words; Ctrl+Z from the tab brings one back, and again redoes; leaving the note saves the field; locking takes the tab's words away at once; both panes show it. `ipc.rs`: the six commands, and that none accepts an agent's edits.
- [ ] **Step 2:** `pnpm --dir app test -- comments CommentsTab App`, `cargo test -p waymark-app`. Expected: FAIL.
- [ ] **Step 3: Implement.** Send typing first (`saves.flush`), then ask; `base` is the session's version, through a getter in `saves`. The bar gets its Comment button. Notes that lock clear the field and tab in the step that closes their panes.
- [ ] **Step 4:** Rust and Tauri checks. **Commit** `feat(tauri): comments beside the text`.

### Task 7: Comments on the Mac

**Waits for:** 3, 5.

**Files:** Create `WaymarkKit/Comments.swift` (`CommentsModel`, `movedRange`), `apple/Waymark/Editor/CommentCards.swift`, `CommentTests.swift`. Modify `Browser.swift` (loads with the note, drops with a lock), `StyledEditor.swift`, `MarkdownTextView.swift` (underline, `textContainerOrigin`, menu), `MarkdownFragment.swift`, `NoteDetailView.swift`, `Commands.swift`, `SelectionBar.swift`.

**Interfaces:**
```swift
@MainActor @Observable public final class CommentsModel {
    public private(set) var placed: [PlacedComment]        // follows typing; `at: NSRange?`
    public var open: String?; public var draft: Draft?     // Draft: words, text, range, id if it is an edit
    public func textChanged(_ edit: TextEdit); public func refresh() async   // ruling 13
    public func save() async throws; public func delete(_ id: String, undo: UndoManager?) async; public func place(_ id: String, at: NSRange) async throws
}
/// Tops of cards that want to stand at `wanted`, none over another, `open` at its own height.
public func cardTops(_ wanted: [CGFloat], heights: [CGFloat], gap: CGFloat, open: Int?) -> [CGFloat]
```

- [ ] **Step 1: Failing tests:** Task 6's list for the model, with `Browser`; `cardTops` with ten on one line, one taller than the window, `open` in the middle; `undoOfADeletion` between two typed words, three ⌘Z, with Vim's `u` too; `lockTakesTheCardsAway`; `theTextMovesOnlyWhenThereIsRoom` for widths 700 to 1,400 and all three line widths; `aHeldPlaceStays` when it moves.
- [ ] **Step 2:** `swift test … --filter Comment`. Expected: FAIL.
- [ ] **Step 3: Implement.** The underline is drawn by `MarkdownFragment`, so it stands beside spelling marks and link lines. Cards are hosted in a subview that scrolls with the text; their heights are asked for only for comments whose lines are in sight, through the layout that is there. The move of the text is an override of `textContainerOrigin`, after `holdPlace`. A card is a group for VoiceOver: "Comment on plays a key role".
- [ ] **Step 4:** Mac and iPhone checks, the freeze sequences with 500 comments, the cost in Global Constraints. By hand in a copy: resize the window slowly over the edge between cards and popover; an image and a table beside cards; the recording panel opened beside them. **Commit** `feat(mac): comments beside the text`.

### Task 8: The outline on the Mac

**Waits for:** 3, and `folds.json` from Task 9.

**Files:** Create `WaymarkKit/FoldRules.swift` (`headings`, `lineRules`), `apple/Waymark/OutlineLines.swift`, `FoldRuleTests.swift`. Modify `NoteDetailView.swift`, `Commands.swift`.

**Interfaces:** `public struct Heading: Equatable { let level: Int, title: String, at: Int }`, `public func headings(in: String) -> [Heading]`, `public func thinned(_: [Heading], to count: Int) -> [Heading]`.

- [ ] **Step 1: Failing tests:** the headings of `folds.json`; `thinned` keeps order and top levels, 200 to 40; `current` above the first heading, between, at the end; titles without highlight marks and `#`.
- [ ] **Step 2:** `swift test … --filter FoldRule`. Expected: FAIL. **Step 3: Implement:** two headings and 600 pt or nothing at all; headings are read again 300 ms after typing; the list is a popover that opens after 200 ms under the pointer or by a click, closes when it leaves, and takes ↑ ↓ Return Esc and typing the first letters when it comes from View › Outline. A jump goes through the path links use and puts the heading at the window's top.
- [ ] **Step 4:** Mac and iPhone checks. **Commit** `feat(mac): the outline at the edge of the text`.

### Task 9: The fold rule, and folding on Windows and Linux

**Files:** Create `app/src/test/cases/folds.json`, `app/src/lib/folds.ts`, `folds.test.ts`. Modify `EditorPane.tsx`, `lib/{tree,shortcuts,vimCommands,editorKeys}.ts`, `vimHelp.ts`, `docs/vim.md`, `theme.css`, `App.tsx`, `package.json`, `pnpm-lock.yaml`.

**Interfaces:**
```ts
export type Fold = { line: number; from: number /* end of the first line */; to: number; lines: number }   // `line` from 1
export function foldsOf(text: string): Fold[]
export const folding: Extension           // field, gutter, "4 lines", keys, the rules of 22 and 23
export const setFolds: StateEffectType<{ line: number; fold: boolean }[]>
export function reveal(view: EditorView, from: number, to?: number): void
export const foldMemory: { load(id: string, locked: boolean): Kept[]; save(id: string, locked: boolean, k: Kept[]): void; forget(ids: string[]): void }
```

- [ ] **Step 1: Write `folds.json` and commit it:** `[{name, text, headings: [[level, title, line]], folds: [{line, last, lines}]}]`: levels in and out of order, no text under a heading, first line, tabs, items with paragraphs and blank lines, an item then a paragraph at its own indentation, nested, a fence in an item with less indentation inside it, `#` in a fence, front matter, `\r\n`, blank ends.
- [ ] **Step 2: Failing tests.** The cases; `outline()` gives the same headings. For the editor: each sentence of the design's Fold part and of rulings 22 to 24, one test each, among them: Backspace and Delete at each edge; Return, Tab, Alt+↑ and Ctrl+X on a folded line; copying a selection over a fold; a change from the other pane inside leaves it shut with the dot, and a line added under it is hidden too; undo inside opens it; Fold All leaves the first line, then one line opened keeps its inner folds; a click below a fold; 500 notes, the oldest goes; a locked note writes nothing and locking deletes its entry; search result, link, outline and comment inside a fold open it; the preview shows all; `basicSetup`'s other keys still work.
- [ ] **Step 3:** `pnpm --dir app test -- folds EditorPane tree`. Expected: FAIL.
- [ ] **Step 4: Implement.** `foldsOf` runs once a change and only if there is a fold or a pointer over the gutter; else the visible lines are asked alone. Hidden ranges are block replacements from a state field and in `atomicRanges`. Each jump calls `reveal` first.
- [ ] **Step 5:** Tauri checks, 1 MB with 50 folds against Global Constraints. **Commit** `feat(tauri): fold headings and lists`.

### Task 10: How to hide lines on the Mac: a trial

**Waits for:** 3, 7, 8. **No product code is merged from this task,** only its report in the commit message and in ruling 25.

- [ ] **Step 1: Build a harness** in a scratch copy of the app (own bundle id and `--data-dir`), from the sequences in the work on issue #1: its six seeds and the ten sequences that used to freeze, held ⌘Z and ⇧⌘Z at 5 and 33 ms a step, with the keyboard in the text, in another field and mixed; 5,000 lines with pictures, tables and wrapped lines, 40 folds, folding and unfolding between the steps.
- [ ] **Step 2: Try A,** then, only if a line below fails, B.

  | Measured | Passes |
  |---|---|
  | Freezes (12 s without a step) | 0 in all sequences, both speeds, and in 5,000 random changes |
  | TextKit's list of lines against the text | never wrong; no two lines at one height |
  | The cursor's line when a fold above it opens or shuts | moves less than 0.5 pt, 200 times |
  | Height of the text | the visible lines' own, plus 0.02 pt a hidden line at most |
  | Fold or unfold 4,000 lines · Fold All of 1,000 folds | under 100 ms · under 300 ms, release |
  | A key press with 50 folds | under 2 ms more than without |
  | VoiceOver by line and by word | hidden lines aren't read, the number is, and the next line follows |
  | ⌘F, and Find Next into a fold | the match is found, `reveal` can open it before it is drawn |
  | Drag, ⇧↓, ⇧-click and ⌘A over a fold, then copy | hidden lines are in the copied text; no stray highlight is drawn |
  | Cursor by ↑ ↓ ← →, ⌥→, a click under the fold | lands in a visible line, or can be put there in `willChangeSelection` without a flicker |
  | Printing, spelling, Writing Tools over a fold | the whole text, no crash |

- [ ] **Step 3: Decide by the table alone.** All lines passed: that way. A line failed in both ways: stop, report the numbers, and Task 11 doesn't start. No limit is loosened to make one pass.
- [ ] **Step 4: Commit** the numbers in ruling 25: `docs(plan): how the Mac hides folded lines`.

### Task 11: Folding on the Mac

**Waits for:** 10 passed.

**Files:** Create `WaymarkKit/Folding.swift` (`Folds`, `FoldMemory`), `FoldTests.swift`, `apple/Waymark/Editor/FoldMarks.swift`. Modify `FoldRules.swift`, `EditorBlocks.swift`, `StyledEditor.swift`, `MarkdownTextView.swift`, `MarkdownFragment.swift`, `NoteDetailView.swift`, `Commands.swift`, `Browser.swift` (forgetting at a lock), `VimLayout.swift` (`j`, `k`).

**Interfaces:**
```swift
@MainActor public final class Folds {
    public private(set) var shut: Set<Int>                        // starts of first lines
    public func textChanged(_ edit: TextEdit, in text: String, byUser: Bool) -> [NSRange]   // lines to style again
    public func set(_ lines: [Int], shut: Bool) -> [NSRange]
    public func reveal(_ range: NSRange) -> [NSRange]
    public func visible(_ selection: NSRange, from old: NSRange) -> NSRange    // ruling 23
    public func hidden(in range: NSRange) -> [NSRange]
}
```

- [ ] **Step 1: Failing tests:** `folds.json`; Task 9's list for the editor against a real text view in a window; `tablesAndPicturesInAFold`: hidden, no picture asked for, right again when opened; `aFoldAndVim`: `j`, `k`, `dd`, `V`; `lockedFoldsStayInMemory` (a `UserDefaults` suite of the test); `aTemplateAndQuickCaptureHaveNone`.
- [ ] **Step 2:** `swift test … --filter Fold`. Expected: FAIL.
- [ ] **Step 3: Implement** the way Task 10 chose. The triangle and number are drawn by `MarkdownFragment` and hit in `mouseDown` before the text; for VoiceOver they are elements of their own. Every fold and unfold goes through `holdPlace(at:)` with the clicked line. Changes from elsewhere come through `take(_:)` and pass `byUser: false`. The cards of comments in a fold go, and the number says how many.
- [ ] **Step 4:** Mac and iPhone checks, and the whole table of Task 10 again on the built feature. **Commit** `feat(mac): fold headings and lists`.

### Task 12: Docs and the whole check

**Files:** `README.md`, `docs/README.md`, `docs/architecture.md`, `docs/vim.md`, `HelpWindow.swift` (`helpText`: `==words==`, the dots, folding, comments, shortcuts), `vimHelp.ts`, the design (Status, and "Calls made while planning").

- [ ] **Step 1: README:** the four things, the shortcuts in each app, that Obsidian shows `==` too. Known limits: rulings 5, 9, 10, 11, 15, 22 and 24; that a deleted comment's words stay in the note's history as deleted text does; that agents read comments; that a copy or an export has none; update every device.
- [ ] **Step 2: architecture:** `marks.rs`, `comments.rs`, the value of a comment, the order of ruling 9, `folds.json`. Compare the lists: every shortcut stands in `lib/shortcuts.ts`, `Commands.swift`, both help texts and the shared rules.
- [ ] **Step 3: Every check** in Global Constraints from a clean checkout. In release builds the costs there. Two real devices over a server: a comment written, moved, deleted and put back on each, one locked in between.
- [ ] **Step 4: Commit** `docs: fold, highlight, comment and outline`.

---

### Task 13: The iPhone (waits for the iPhone)

**Files:** `apple/WaymarkPhone/Editor/`, `NoteView.swift`, two new sheets; `apple/WaymarkPhoneUITests/`.

- [ ] Highlights: `PhoneTheme` draws `.highlight`; colours in the edit menu. Commit `feat(ios): highlights`.
- [ ] Comments: `CommentsModel` as it is, "Comment" in the edit menu, a sheet for one and for all. Commit `feat(ios): comments`.
- [ ] Outline as a sheet, then folding by a tap on the triangle, with Task 10's table run on a real iPhone first. Commit `feat(ios): outline and folding`.

## What only a person can check

**Mac:** VoiceOver through a fold, a highlight and a card; the bar over a selection near the window's top and in full screen; highlighting while typing Vietnamese with Telex; a trackpad scroll over 40 folds; whether the text's move for the cards feels right.

**Windows, Linux (real windows):** Ctrl+Alt+M, `.` `[` `]` on a German, a French and a Vietnamese keyboard, where AltGr is Ctrl+Alt; the dots 🟢🔵🔴🟣 in the system's emoji font; Narrator on the tab and the triangle.

**Between devices:** one note, both typing in and around commented words offline, then synced.
