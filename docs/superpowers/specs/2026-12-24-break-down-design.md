# Break Down a source into cards: design

Status: approved 2026-12-25 (Claude's calls under delegation, 2026-12-24). Corrected 2026-12-26 with its plan, `../plans/2026-12-26-break-down-plan.md`, where the code, the API or the plans it stands on differ.
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.
Mockup: board MacBreakDown in the Waymark mockup canvas (states Pick a source, Review cards, Whiteboard result).
Depends on: `2026-12-24-ai-assistant-design.md` (providers, keys, the runtime loop, citation links, agent edits). It also builds on the PDF highlights, whiteboards, web clipper and Readwise/Zotero drafts of the same date.

## Why

Heptabase's pitch: "Break any source into cards, by hand or with AI, then read deeper through every citation." The user reads long things: ETS test books, papers for Waymark ("Local-first software"), client briefs, Readwise books, and recordings of talks. Today what they learn stays inside one long PDF or note. Breaking a source into small cards, each one idea with a link back to the exact spot, turns reading into notes they can link, put on a whiteboard and find again.

## Goals

- From a PDF, a clipped page, a recording, an imported Readwise/Zotero note or any note, make about 10, 20 or 30 cards, with AI or by hand.
- Each card is a title and 1–3 sentences, plus a quote kept as a citation that opens the exact page and passage, note line or recording time.
- The user reviews every card (keep, edit, merge, drop) before anything is created.
- Create makes the kept cards as notes in a new notebook (or under a tag), and a whiteboard grouped into sections with labelled connections.
- Long sources are done chapter by chapter, with the cost shown first, progress, Pause and Go On.

Non-goals: fetching YouTube or podcast transcripts from the web (a later web clipper step), flashcards (study mode already makes them from `::` lines), re-running a breakdown to update cards when the source changes, breaking down several sources at once, an MCP tool for it.

Anti-goals: no card may cite a spot that isn't in the source; a card whose quote isn't found can't be kept. Nothing may be created, and no money spent, before the user presses Break Down and then Create. One Undo must take back everything a breakdown made.

## Approaches

- (a) **Chosen: one request per chapter with structured output, then one small pass for connections and grouping.** Each chapter goes to the assistant's provider with the text marked with the same `⟦r12⟧` refs the assistant uses, and comes back as JSON cards (title, body, quote, ref). Chapters run one at a time, so cards appear as they finish, Pause stops spending, and no request is huge. The final pass sees only card titles and bodies, so it's cheap.
- (b) The whole source in one request. Simpler, but a 300-page book is slow, can't be cancelled partway, and spreads 20 cards unevenly. Rejected.
- (c) Let the chat assistant do it with tools (`create_note` per card). It would write notes before the user reviewed them, and the result would be hard to undo as one. Rejected. A chat request "break this down" opens this flow instead.

How a PDF span is cited without a highlight:
- (i) **Chosen:** during review the card holds the page and the source's own words; the viewer finds them in its text of the page (PDFKit, pdf.js and Vision give different text, so character offsets don't carry over). On Create, each kept card's passage becomes an **AI highlight** in a sixth colour, `ai` (violet, drawn with a dashed outline), linked to the card note. The cards then show in the PDF and its highlights panel like the user's own highlights, but stay distinguishable from them.
- (ii) Only `span` links, with no highlight. Nothing marks the PDF, so reading the PDF later doesn't show which parts became cards. Rejected.

## Design

### Sources and chapters

- **PDF item.** Chapters come from the PDF's outline (PDFKit `outlineRoot`, pdf.js `getOutline`), using top-level entries, or second-level ones when there are fewer than three top-level ones. With no outline, chapters are 12-page blocks. The text is the stored page text (`pdf_text`); pages without any yet are counted and left out. The user's highlights and comments on those pages go in too, with a tick to leave them out.
- **Note** (a plain note, a clip, a Readwise or Zotero note): `#` / `##` headings split it into chapters. Without them, chunks of about 8,000 tokens split at paragraph breaks. Readwise and Zotero notes are mostly quotes already, so their cards cite the quote's line.
- **Recording**: the transcript of any recording in a note (`MediaText::Transcript`), in chunks of about 10 minutes split at sentence ends, named "0:00–10:00". Word timings give each sentence its time span.
- **YouTube or podcast transcript**: a note whose lines start with a timestamp (`[12:40]`, `(1:02:05)`), such as a Readwise podcast note or a pasted transcript. It works like a recording, but the citation is the note line. When the note's `source_url` is YouTube, the card also gets "▶ at 12:40" (`…&t=760s`).
- The sheet lists the chapters with page range and token count. Each can be unticked (references and appendices are unticked when their title says so). The limit is 40 chapters or 600,000 tokens. Past that, the user unticks chapters until it fits. A chapter over 30,000 tokens is sent as several parts.

### The sheet: Pick a source

- **Break Down…** (⇧⌘J, free in §7 and next to ⌘J for the assistant) is in the PDF toolbar, a note's ⋯ menu, a recording card's menu, the File menu, and the assistant panel's suggestion chips. It opens a sheet for the open item; Change… picks another.
- **With AI / By hand** switch. By hand is the default when the AI isn't set up.
- **Focus question** (optional): it steers which ideas become cards, and the final pass adds up to five focus cards that answer it (counted within the size).
- **Size**: About 10 / 20 / 30, default 20. Each chapter's share is set by its token count, with at least one card per chapter.
- **Estimate**: tokens in and out and the price on the chosen model, plus the other two Claude models for comparison ("Haiku 5.5 about $0.01 · Opus 5.6 about $0.28"). Input tokens are estimated on the device from the characters (÷ 3 for Latin letters, ÷ 1.5 for other scripts, until measured) and corrected from the real `usage` after the first chapter. `count_tokens` isn't used: it would send the whole text before the user agreed. Output is estimated at 300 tokens a card plus 1,500 a chapter. Prices come from the assistant's price table. Local models show "Runs on this Mac · free".
- This sheet is the consent, in place of the assistant's first-send sheet: "Sent to Anthropic with your API key", "What will be sent…" with the exact text, and "Stops at $0.39 and asks" (1.5 times the estimate). If anything it shows has changed when Break Down is pressed, nothing is sent and the sheet shows the new state. Estimates over $1 ask once more: "This costs about $2.40. Break Down?"

### Running

- The runtime's `assistant` module runs it and reports through the same sink that the draft has changed; the app reads the draft again.
- Each chapter request carries a fixed system prompt, the source title, the focus question, and the chapter text with refs. It has no tools and no cache marks (only the short system prompt repeats). It asks for structured output (`output_config.format` with a JSON schema: `cards: [{title, body, quote, ref}]`; the API's own Citations can't be combined with it). Lengths can't be in the schema, so our code checks them. The prompt says:
  - the title is under 60 characters;
  - the body is 1–3 sentences in the source's language;
  - when the user's own highlight comment covers the idea, the body reuses their words (the reading note is another note, with its own privacy, and isn't sent);
  - `quote` is a short exact quote (under 300 characters) found in the unit `ref` names.
  OpenAI-compatible providers and Ollama get `response_format` with the same schema. A `schema_enforcement_failed` stop, a refusal, a cut-off answer or a broken connection has been or may have been paid for, so the chapter shows why and "Try Again" with its price; nothing of this kind is retried by itself.
- **Checking.** For each card, code looks for the quote in the chapter, comparing letters and digits only; the ref says which hit is nearest. What the card stores and shows is the source's own words at that place, never the model's string. Then it sets the precise anchor:
  - a PDF: the page, or `h=` if the quote lies inside one of the user's highlights;
  - a note: line and key;
  - a recording: the `t=` span of the sentences.
  Cards that fail are dropped and counted ("2 cards dropped: their quote isn't in the source"). The line opens to show them; the user can select a passage in the source and press Use as Quote. Every quote is found again at Create.
- **Final pass**, after the last chapter: one request with only the card ids, titles and bodies. It returns connections (`from`, `to`, a label of 1–3 words, at most one per card pair, at most 1.5 × the card count), 3–6 themes with a card list each, and the focus cards. This request sees no source, so a focus card can't quote: it names the cards it rests on, and code gives it their citations. One that names none is dropped.
- **Progress** is shown at the top of the review list ("Chapter 5 of 6 · 17 cards so far", a bar, "$0.11 of about $0.14"). **Pause** lets the running chapter finish; Stop Now breaks it off and says what it may have cost. Cards from finished chapters stay in review, and **Go On** runs the remaining chapters later. A finished chapter is never sent again.
- The draft (cards, edits, connections, cost so far) is saved on the device under `assistant/breakdown/<id>.json` after every chapter and every edit, so quitting doesn't lose a paid run. "Go On with Break Down" shows on the source until Create or Discard. Drafts aren't synced, and go when the source is locked or deleted for good.

### Review cards

- The source's view is replaced by the review list (Mac: on the left, with the source on the right, scrolled to the selected card's page or line, its quote in a dashed violet outline and the user's highlights in their colours).
- Cards are grouped by chapter. Each row has a Keep checkbox (on by default), the title, the body, the quote in italics, and a citation chip: "p. 4 · ✦ new AI highlight", "p. 3 · your highlight", "line 41", "🎧 12:40".
- **Edit** (↩ or double-click) edits the title and body in place. The quote and citation don't change.
- **Merge** (select two or more, ⇧⌘M): one card keeps the first title and joins the bodies, keeps every citation (the first becomes the quote, the others are listed as "Also: p. 5"), and takes over their connections.
- **Drop** (⌫) greys the card out. Restore brings it back.
- **+ Card** adds a card from a selection in the source pane.
- The footer has **Put in**:
  - New notebook "<source title> — Break Down" inside the source's notebook (default; not "cards", which are study mode's);
  - An existing notebook;
  - Tag only, `#breakdown/<source-slug>` in the source's notebook. The source's own tags aren't copied.
  Next to it: **Whiteboard** (on by default; "· 9 connections"), **Group by** Chapter (default) or Theme, and **Create N Notes** (⌘↩). Nothing exists in the vault until then.

### Create

One core call `make_breakdown(plan)` does it all, under the agent name "Break Down · <model>". A note is a file and there is no transaction over several, so all ids are chosen first and the record is saved before the first note: a Create that broke off can be finished or undone.
- **Notes**: one per kept card, through the `create_note` path, so each is an agent edit (§5). The body is the 1–3 sentences, a blank line, then the citation in the PDF design's quote form: `> quote` then `> — [Local-first software, p. 4](waymark://pdf/<id>?page=4&h=<hid>)`. A note line becomes `> — [Note title](waymark://note/<id>?line=41&k=…)`, and a recording becomes `> — [🎧 Standup, 12:40](waymark://note/<id>?media=<hash>&t=760.2,771.9)`. Merged cards list the extra citations as links under the quote. Focus cards go first in the notebook.
- **AI highlights**: for each PDF card whose quote isn't inside a user highlight, a highlight with `color: "ai"`, the passage's rects, the quote and `note_id` set to the card note (highlights have no agent field; the colour says it). A page without a text layer gets none, and its link opens the page. This amends the PDF design, which says no tool creates highlights: only Break Down creates them, only in the `ai` colour, and no MCP tool does. The highlights panel gets an "✦ AI" filter chip. Recolouring an AI highlight makes it the user's own.
- **Whiteboard** (if on): a board in the same notebook, titled "<source title> — Break Down". The source item is a card at the far left. There's one section per chapter or theme, with cards in a grid of three columns inside each (a separate section for focus cards on the right). The connections are the suggested ones with their labels, between kept cards only. Boards have no agent review, so the board isn't an agent edit; the record covers it.
- **Record**: the workspace document gets `breakdowns[<id>]` with the source's id, model, time, notebook, tag, note, board and highlight ids, a hash of each note as it was made, the chapters done, and the cost. It holds no words of the source. It syncs (it's small). The source shows a chip "Broken down 24 Dec · 13 notes ↗" that opens the board or the notebook.
- The app opens the board with the banner "✦ Made by Break Down · Claude Sonnet 5.6": what was made, the cost, Show Changes, Keep All (marks everything reviewed), **Undo Break Down**. Undo goes by the record, because `undo_agent_edit` refuses a note that was already reviewed: notes and board that are still as they were made go to the Trash, and AI highlights the user hasn't commented on or recoloured are removed. Anything the user changed since is kept and listed ("2 notes you edited were kept"). Each note can also be undone on its own from "Edited by agents".

### By hand

The same review list, without AI. Nothing is sent and it's free.
- Starting cards:
  - **a PDF**: one per user highlight. The title is the comment's first sentence or the quote's first 60 characters, the body is the comment, and the citation is the highlight.
  - **a Readwise or Zotero note**: one per quote block.
  - **any note**: one per blockquote or per `##` section.
  - **a recording**: empty, filled with + Card from transcript selections.
- Grouping is by page or chapter. There are no connections, unless the user presses "Suggest Connections (about $0.01)", which runs only the final pass.
- Notes made by hand are the user's own, not agent edits (§5 covers agent changes only). They still get a `breakdowns` record, so Undo Break Down trashes them as one while they're unchanged.

### Mac, iPhone, Tauri

- **Mac**: as above and in the mockup. The review list keys: ↑/↓ move, Space toggles Keep, ↩ edits, ⇧⌘M merges, ⌫ drops, ⌘↩ creates, Esc closes, with the draft kept.
- **iPhone**: Break Down… in the ⋯ menu of PDFs, notes and recording cards. The sheet is a form. Review is a full-screen list: swipe left to drop, tap to edit, Select for merge, and the source opens as a sheet from a card's citation chip. The board is created the same way and opens in the whiteboard view.
- **Tauri**: the same sheet and review list in SolidJS (Ctrl+Shift+J), through Tauri commands to the runtime. AI highlights show in pdf.js as dashed overlays.

### Agents and the assistant

There's no MCP tool: external agents can already create notes with the existing tools (boards they only read). In the assistant chat, "break this down" answers with a button that opens the sheet prefilled (a small tool this feature adds to the assistant's list; the assistant has no `open_link`), so review and Create always happen in this flow. `read_whiteboard` and `read_pdf` show AI highlights with colour `ai`.

### Search and export folder

Cards are normal notes and are searched as usual. For a PDF, their quote links put them under its backlinks ("13 notes link here"); for a note the chip leads to them, since `waymark://note/` links aren't indexed. `color:ai` filters highlights in the PDF panel. The export folder writes cards as `.md`, the board as `.canvas`, and AI highlights in `.highlights.md` with `(ai)` after the link.

### Locked and Personal notes

- A locked note can't be a source, with AI or by hand. The menu item reads "Locked notes can't be broken down", because cards would copy its text into unlocked notes. Locking a source deletes its draft; notes already made from it stay unlocked, and the lock dialog says so. A source in the Trash has to be restored first.
- A Personal source follows the assistant's "Personal notes" setting for AI (by hand always works). The new notebook is created inside Personal, so the cards stay Personal. A board in the Personal notebook is Personal (whiteboards design).

### Sync

Notes, the board and highlights sync as they always do. `breakdowns` lives in the workspace document. Drafts stay on the device. Two devices that each break down the same source make two separate results, which is accepted.

### Build order

After the assistant (its runtime module and refs), PDF highlights and whiteboards:
1. By hand for PDFs and notes (review list, Create, `breakdowns` record, Undo), on the Mac, Windows and Linux.
2. AI for them, with Claude (chapters, estimate, checking, the final pass, `ai` highlights).
3. Recordings and timestamped transcripts, other providers, the button in the chat.
4. iPhone, when its work goes on.

Without whiteboards, Create makes notes only, and the Whiteboard checkbox is hidden.

## Left to the builder

- Matching quotes to page text when PDF text has hyphenation or ligatures (normalise both sides).
- The grid layout inside sections when cards have very different heights.
- The exact prompt text and the JSON schema field limits.
- Turning the words found on a PDF page into line rects for the AI highlight (the viewer already does this for selections).
- How long the review list stays fast with 30 cards and the source pane open on iPhone.

## Calls made by Claude (not by the user)

- One structured-output request per chapter, run one after another, plus one final pass for connections, themes and focus cards; not one big request, and not the chat tools.
- PDF passages are kept as page and words during review and become `ai`-colour highlights (violet, dashed) on Create; only Break Down makes them (amends the PDF design).
- Chapters: PDF outline, else 12-page blocks; note headings, else about 8,000-token chunks; 10-minute transcript chunks. Limit 40 chapters or 600,000 tokens.
- Cards per chapter by token share, at least one each; up to five focus cards within the size.
- A card whose quote isn't found in its chapter is dropped and counted; what is shown is always the source's own words.
- Estimate on the device from the characters, never through `count_tokens`; 300 output tokens a card plus 1,500 a chapter; stop at 1.5 times the estimate; confirm again above $1.
- Drafts saved locally after every chapter and edit, kept until Create or Discard, not synced.
- Default Put in: a new notebook "<source> — Break Down" inside the source's notebook; Tag only uses `#breakdown/<slug>`.
- Board: source card on the left, a section per chapter (or theme), three-column grids, focus section on the right; at most 1.5 × cards connections.
- One `breakdowns` workspace record per run, for the source chip and Undo Break Down.
- By-hand cards aren't agent edits, but undo as one.
- Shortcuts ⇧⌘J (Ctrl+Shift+J on Tauri) and ⇧⌘M merge in the review list; no MCP tool.
- Locked notes can't be sources; Personal sources make Personal notebooks.
- YouTube and podcast transcripts count only once they're notes with timestamped lines; no fetching.
