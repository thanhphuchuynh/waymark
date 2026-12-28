# Fold, highlight, comment, outline: design

Status: approved 2026-12-28 (the mockup [NoteMarks.html](../../design/waymark/NoteMarks.html)), corrected the same day with the [plan](../plans/2026-12-28-note-marks-plan.md)
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs. It amended §2, §3, §4 and §7 there.

## Why

The user keeps study notes: word lists with examples under each word, model answers, their own remarks beside them. Notion does this with toggles, coloured text and margin comments. In Waymark a long note can only be scrolled, nothing can be marked, and a remark has to go into the text itself.

## Goals

- Fold headings and list items, so a word list can be read as a list and tested against.
- Mark words in five colours, in plain Markdown.
- Write a comment on words without changing the text. It syncs and is never lost with its words.
- See the headings of a long note and jump to one, on the Mac as in the Windows and Linux app.

Non-goals: coloured text; replies, mentions or resolving (one person's notes); comments by agents; comments on pictures, recordings and formulas; folding quotes and code blocks; folds that sync.

Anti-goals: folding never changes a note and hidden text is never lost unseen. A comment never moves to words it wasn't written on without the person asking.

## Approaches

- **Folding.** (a) Toggle syntax in the text (`<details>`): survives an export, but it is noise in every other editor, and a list has to be written for it. (b) **Chosen:** a view of the note. Whatever has lines under it can be folded.
- **Highlights.** (a) `<mark style=…>`: any colour, unreadable as text. (b) Stored apart from the text, as in PDFs: invisible to every other editor. (c) **Chosen:** `==words==`, which Obsidian reads too, with a coloured dot after the opening marks for the other four colours.
- **Comments.** (a) Footnotes, or `%%…%%` in the text: portable, but each remark breaks up the sentence it is about. (b) By position or quoted words alone: goes wrong as soon as another device edits. (c) **Chosen:** in the note's document beside the text, held to its first and last letter by Loro cursors, which follow edits from every device.

## Fold

- **What folds.** A heading: everything down to the next heading of the same or a higher level. A list item: the lines under it that are indented deeper, with blank lines between them. Headings and items inside code blocks don't count. The first line stays; what is hidden is shown as "4 lines" after it, counting lines with text. Blank lines at the end stay visible.
- **How.** A triangle left of the line: always there when folded, else while the pointer is over the line. A click on "4 lines" unfolds. View menu: Fold / Unfold ⌥⌘., Fold All ⌥⌘←, Unfold All ⇧⌥⌘← (⌥⌘→ adds a column to a table). Fold All folds every heading but the note's first line, and every item. Windows and Linux: Ctrl+Alt+. and Ctrl+Alt+[ / ].
- **The cursor never stands in hidden text.** Arrow keys step over a fold. If the cursor is inside when it is folded, it goes to the end of the first line. Return at the end of a folded line makes a new line after the hidden ones. Delete that would join hidden text to a visible line unfolds first; so does deleting the first line alone, as Vim's `dd` does.
- **Selecting** across a fold takes the hidden lines along: copy, cut, delete and drag treat them as selected.
- **It unfolds** when Find, search, a link to a line, a task in the journal, a comment, undo or redo leads inside.
- **Changes from elsewhere** (another device, an agent, restoring a version) inside a fold leave it folded, with a dot beside the number until it is opened. An agent's lines are listed in the review panel as always.
- **Kept on this device,** not synced, for the 500 notes opened last: the text of the first line, and which one it is among equal lines. If that line is gone, so is the fold. **Folds of a locked note are kept in memory only:** its words may not stand in a preferences file.
- Reading, printing and exporting show everything.

## Highlight

- **In the text:** `==words==` is yellow. A 🟢, 🔵, 🔴 or 🟣 right after the opening marks makes it green, blue, pink or purple. The colours are those of PDF highlights.
- **The rule, the same in every app:** the words don't begin or end with a space and stay on one line; the character before the opening `==` and the one after the closing `==` is no letter, digit or `=`, and no `\` stands before the opening one. So `a == b`, `a==b` and a line of `=====` stay text. Nothing is marked inside code, formulas and link addresses. Bold, links and the like may stand inside, and a highlight may stand inside them.
- **Making one:** select, then a colour in the small bar over the selection, or ⇧⌘H for the last colour used on this device. A selection that ends inside a word grows to the whole word (an apostrophe between letters belongs to it), and one that cuts through bold, italic or struck text, code, a formula or a link takes all of it. Without a selection the word at the cursor is taken. In languages without spaces a word is all up to the next sign. A task's date at either end stays outside the marks, so it still counts, and for yellow so does a dot emoji at the start. Words that wouldn't show in the chosen colour, or would take another highlight of the line with them (words with `==` in them), can't be highlighted, and the app says so instead of writing such marks. Over several lines each line gets its own marks, after its bullet, number, box or `#`; blank lines, code blocks, rules, front matter, lines of only a picture or recording and table rows' `|` stay as they are. With the cursor or selection inside a highlight, another colour changes it, the same colour or ⇧⌘H takes it away. Over several lines it is taken away only if all the words that can be marked have it. Removing where there is no highlight does nothing.
- **The bar** comes when a mouse selection of text ends: five dots, Comment, and Make Card once study mode is built. Not for a selection by keyboard, not while a word is being composed, not in a template bar or Find. Typing, scrolling or Esc closes it. The same commands are in the Format menu and the context menu.
- **Shown:** a background in the colour, the text in its own. On the Mac the marks show while the cursor is in the words, as a formula's source does (bold keeps its marks, faded); the Windows and Linux editor always shows them, its preview never. Colour isn't the only sign: VoiceOver reads "green highlight".
- **Elsewhere:** exported HTML and PDF use `<mark>`. Markdown export and the export folder keep the text. List previews and excerpts of links and mentions leave out the marks and dots. They are left out where the text is shown, not when the index is written: the index keeps the note's text to the letter, as a damaged note is recovered from it. Titles are plain text, and what is typed there stays. Search finds the words beside marks.

## Comment

- **Writing:** select words in one or more lines, then Comment in the bar, or ⌥⌘M. A field opens beside them; ⌘Return or Save keeps it, Esc or Cancel drops it (asking when more than a line was typed). At most 10,000 characters, and 10,000 characters of words. Comments may overlap.
- **Shown:** the words get an amber underline, which no link or spelling mark uses.
  - *Room beside the text* (240 pt or more in the Mac window; a note with comments moves its text left to make it, if that is enough): cards at the height of their words, pushed down so that none cover another. A click on the words or the card lights up both.
  - *No room:* a click on the words opens the card there. ⌥⌘M with the cursor in commented words does the same from the keyboard.
  - *Windows and Linux:* a third tab, Comments, in the side panel, in the order of the text. A click goes to the words.
  - In folded text the number of lines is followed by "1 comment".
- **A card:** when it was last changed, the text (plain, addresses can be clicked), Edit, Delete. Deleting can be undone with ⌘Z until the note is closed or locked. Writing and editing one can't.
- **When the words change,** the comment stays on what is left of them, and on what is typed between them. With the last letter gone it ends with its words, not with all that is written on; with the first letter gone, letters and digits typed right before what is left belong to it ("paris" → "Paris"). When an undo brings back what was missing, it is whole again. After an agent rewrote the sentence, a piece of it can be all that is left.
- **When they are all gone,** it isn't lost: it waits at the top of the margin or tab with the old words struck through, and Put on Selected Words or Delete. It is shown again where the exact words come back in the same place, as after an undo. It is also shown where they stand once and only once in the note, after a cut and paste within the note or a restored version, but only if they stood nowhere else when it was written: else a comment on one of two equal words would go to the other. Both only if they came into the note after one of the comment's own letters had gone: the same words written elsewhere never get it. Copy, paste, then delete the original: it waits. That is worked out each time and writes nothing. In a very long note with many comments on deleted words an answer takes about 250 ms at most for them; the others come a moment later and never get a wrong place.
- **Moves with the note,** not with the text: pasting commented words into another note leaves the comment behind, waiting.

### Where it lives

- In the note's document, a map `comments`: `<id>` → one value with `start` and `end` (encoded cursors on the first and the last character), `quote` (the words when it was written or last put somewhere), `text`, `created_at`, `changed_at`, `once` (the words stood nowhere else), `version` (the note's version in which the words were chosen; equal words that were all there by then never get the comment), and `deleted: true` for a deleted one. A deleted entry keeps no text or quote; the note's history still has them, as it has deleted text. Two devices editing one comment: the later one wins as a whole.
- A comment moves the note's edited time. It is not a version and restoring a version leaves comments alone.
- An older Waymark keeps the map and shows nothing of it. A cursor or field this version can't read is skipped and kept.
- Not copied: into a note made from a template.

### Who sees it

- **Locked note:** sealed with the note's body, in the same document. Nothing of it in the index, lists or messages while locked, or in the index at all.
- **Search in the app** finds a note by its comments and says "Found in a comment". Personal and Trash as for the text.
- **Agents:** `read_note` adds a section `## Comments` after the text, each with its words, and a line that says it is no part of the note; if an agent sends it back with the text, it is cut off. What an agent may not read, it gets no comments of. No tool writes them.
- **AI assistant:** as agents.
- **Export folder:** no comments. **One-off export:** a switch "Comments", off at first; on, they stand at the end as a list with the words quoted. This waits for the export design's window.
- **Spotlight:** no.

## Outline (Mac)

- Short lines at the right edge of the text, one for each heading, longer for higher levels, the current one dark. Only with two headings or more, and only in a window at least 600 pt wide. More than fit: evenly thinned.
- The pointer over them, or a click, opens the list of headings, indented by level; a click goes there and unfolds what is in the way. The list can also be opened with View › Outline and used with the arrow keys.
- The Windows and Linux app has its Outline tab. It gets the unfolding.

## Study cards

When study mode is built: a card's back also shows the lines under its line in the list, and the comments on any of them. They are no part of the card's key: editing them keeps its progress.

## iPhone, later

As in the mockup: tap a triangle, colours and Comment in the edit menu, a sheet for a comment and for the outline. It waits until work on the iPhone app goes on. Until then the iPhone shows `==` as text and keeps comments untouched.

## Risks

- **Folding on the Mac** hides paragraphs from TextKit 2, whose guessed heights caused the freeze and the jumping of issue #1. The plan starts that part with a measured trial and its own way back; it begins only when that fix is in `main`.
- **Cursors** on deleted letters need the note's history. Tried for the plan over delete, undo, restore, sync in both orders and a reload: they follow edits, but not an undo of the first letter or of all words. The quote does that part (plan, ruling 9).

## Order

1. Highlights (the rule, then Windows and Linux, then the Mac): useful alone.
2. Comments in the core, search and agents; then the Windows and Linux tab; then the Mac's margin.
3. Outline on the Mac.
4. Folding: Windows and Linux, then the Mac.
5. Later, each with its own feature: Make Card and card backs, the export switch, the iPhone.

The Mac parts wait for the fix of issue #1 and for Vim on the Mac, which change the same editor.
