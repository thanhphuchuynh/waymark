# Study mode (flashcards and listening cards): design

Status: approved 2026-12-22
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.
Mockup: Waymark mockup artifact, row "Reminders and study mode" (board MacStudy: Cards in a note, Review, Listening card).

## Why

The user practises for an English listening test (ETS) in Waymark: recordings with transcripts, vocabulary notes. Study mode turns that material into spaced-repetition practice, so it's reviewed at the right time instead of re-read: vocabulary as flashcards, and lines from recordings as dictation ("type what you hear"). It reuses transcripts (audio design) and notifications (reminders design).

## Goals

- Cards written as plain lines in notes; no separate card editor.
- Listening cards made from a transcript line in one click.
- A review session with spaced-repetition scheduling (FSRS), keyboard-first.
- Review history syncs, so the same cards are due on every device.
- A daily "cards due" notification.

## Non-goals

- Cloze deletions, image occlusion, multi-line cards (later; the syntax leaves room).
- Importing or exporting Anki decks.
- Training FSRS parameters on the user's history (default parameters in v1).
- Typing the answer for text cards (reveal and self-grade only).
- Pronunciation practice (speaking and scoring).

## Anti-goals

- Card syntax or review data that clutters the note text.
- Losing review history when two devices review offline and then sync.
- Editing a typo in a card resetting its progress.

## Approaches

- **Where cards are defined.** (a) A separate card database with its own editor (Anki): rejected, it splits notes from cards. (b) **Chosen:** lines in notes with `::`, as Obsidian's spaced repetition plugin does, so existing Obsidian cards import as they are.
- **Where review progress lives.** (a) Inline comments in the note text (`<!--SR:...-->`, Obsidian's way): rejected, it clutters text and every review rewrites the note. (b) A current-state record per card, last writer wins: rejected, two devices reviewing offline lose one side's reviews. (c) **Chosen:** an append-only review log in the note's document; each card's state is computed by replaying its log in time order, so merging two devices' logs is just their union.
- **Scheduler.** FSRS (open-source, used by Anki) with its default parameters, through the `rs-fsrs` crate (my call): it has Learning and Relearning states with steps in minutes, and it's light. The `fsrs` crate Anki uses was rejected: it pulls in the `burn` ML framework (build time and size for the core, FFI and iPhone) and has no short-term steps. SM-2 rejected: worse at predicting forgetting.

## Design

### Cards in notes

- **Notes opt in** (my call): only notes tagged `#flashcards` are read for cards, as in Obsidian's plugin. Waymark is full of `std::fs`, `Vec::new` and `::1`; without an opt-in every Rust note would fill Study with junk. The note toolbar has "Use for Study" (adds the tag), and Make Listening Card adds it automatically.
- **Separator rules:** `::` must have a space on both sides and sit outside inline code.
- **Text card:** a line `front :: back`, optionally a list item (`- carry out :: to do or complete a task`). `front ::: back` makes two cards, one each way.
- **Listening card:** a line whose front is a link to a stretch of a recording, back = what was said:
  `- [🎧 Questions 98–100](wm-audio://<hash>#t=12.40,16.85) :: Let me show you the laboratory analysis of our exploratory drilling.`
  `#t=start,end` (seconds) is the W3C media-fragment form, so the line stays standard Markdown.
- Lines inside code blocks, quotes and front matter are never cards. Both sides must be non-empty. The editor styles `::` faintly and shows a small Due / New / "in 4 days" label at the end of a card line; a listening card's link shows as a play chip.
- **Making listening cards** (mockup "Cards in a note"): right-click a transcript line in the recording panel → Make Listening Card, which appends the line to the note under a `## Cards` heading (created if missing) with the line's start and end from the word timings, padded by 0.3 s. Make Card from Selection turns selected text in the transcript or the note into `selection :: ` with the cursor after `::`.

### Card identity

- A card's key is its note id plus its normalised front (lowercase, collapsed spaces, trimmed); for a listening card, the audio hash and time range.
- **Edits keep progress** (my call): when a note is saved, the core compares the card list with the previous one. A card whose front changed but whose back and line position are unchanged (or whose back changed and front is unchanged) keeps its history: the core writes a `rename` entry into the log (old key → new key). Anything else is a new card.
- Deleting a card line drops it from studying; its log entries stay (so undoing the delete brings back its progress) until the note is permanently deleted.
- Two identical fronts in one note are one card (the first line wins); the editor marks the duplicate.

### Review log and scheduling

- The note's Loro document gains a `study_log` list. Each entry: card key, time (UTC ms), grade (again / hard / good / easy), the device id, and for listening cards the words typed and the score. `rename` entries as above.
- **State** (due time, stability, difficulty, reps, lapses) is computed by replaying a card's entries in time order through FSRS (desired retention 0.9, Settings › Study). Concurrent reviews from two devices both count; replay order is by time, then device id, so every device computes the same state.
- **Not an edit** (my call): a review changes the note document but doesn't touch the user-visible `updated_at`, so studied notes don't jump to the top of lists, Spotlight isn't re-indexed and the note doesn't look edited. Sync gets its own internal change marker (`changed_at`, bumped by any change including reviews) so reviews still reach other devices. Version history hides changes that only touch `study_log`.
- **Index.** A `cards` table (note id, key, kind, front, back, notebook, due, state) is rewritten for a note whenever its text or log changes, so "due now" is one query (`due <= now`). Rebuilt with the index.
- **Limits.** New cards per day: 20 (Settings › Study), counted across devices from the log. Reviews: no limit.
- **Size.** About 40 bytes an entry; a year of 20 reviews a day is ~300 KB in the note. My call: fine for v1; compaction (folding old entries into a state snapshot) is a later change if a note's log grows large.

### Studying (Mac)

- **Sidebar:** a Study item with today's due count (reviews due + new cards available today), and Decks: one per notebook that holds `#flashcards` notes, nested like notebooks, each with its count. A note's toolbar shows "Study N Cards" when it has due cards.
- **Session** (mockup "Review"): opens in the main area. Due reviews first (most overdue first), then new cards in note order, up to the new-card limit. Progress bar and "3 of 16". Space shows the back; 1–4 grade (Again, Hard, Good, Easy), each button showing when the card would come back; ⌘Z undoes the last grade (removes its log entry); Esc or End Session stops (progress so far is kept). Learning steps 1 min and 10 min, relearning 10 min (my call): an Again card comes back after its step in the same session, or at the end of the queue if the session runs out first.
- **Listening card** (mockup "Listening card"): plays the clip on show; Space replays; 0.75× speed toggle. You type what you heard and press Return. The core compares word by word (case, punctuation and contraction spelling ignored; a minimal word alignment) and shows right words green, wrong or missing ones red, "11 of 12 words right". The grade buttons then appear with one pre-selected from the score (all right → Good, ≥ 80% → Hard, else Again), which you can change.
- **End:** a summary (cards reviewed, again count, next due) with Close.
- **Daily notification:** Settings › Study › "Remind me when cards are due", default off, a time (default 19:00). Uses the reminders design's notification setup; one notification "16 cards due" opening the Study view; not sent when nothing is due.

### Rules shared with other features

- **Trash:** cards in trashed notes aren't due.
- **Locked notes:** their cards and logs are inside the sealed document. While unlocked, their cards are kept in memory only, never in the `cards` table (no text, due times or counts on disk), and can be studied from the note's Study button; they're dropped when it locks. The Study count and the daily notification never include them.
- **Personal:** Personal notes' cards are studied normally; agents can't see them.
- **Agents:** they can write cards because cards are text (for example "make listening cards from this transcript"). One new read-only tool, `study_summary(notebook?)`: counts of due, new and learned cards. Agents can't grade reviews.
- **Search:** `card:due`, `card:new`, `card:any` qualifiers.
- **Export folder:** card lines export as written; review history isn't exported.

### Obsidian cards

The Obsidian importer (importers design) recognises the plugin's progress comments `<!--SR:!2026-12-30,12,250-->` on card lines: it strips them from the text and writes one `import` entry per card into `study_log` (due date, interval, ease). Replay starts that card from an FSRS state seeded from them (stability ≈ interval in days, difficulty from ease: 250 → 5, clamped 1–10). Notes tagged `#flashcards` stay tagged, so they become cards straight away.

### Other apps

- **Tauri app:** the same sidebar items, session screen and listening cards (it plays audio and has transcripts), keyboard the same. Notifications as in its reminders design (while running).
- **iPhone:** a natural fit later (study on the bus); not in this design's build.

## Build order

1. Core + Mac + Tauri: text cards, the `#flashcards` opt-in, review log, FSRS scheduling, `cards` index, the sync change marker, sessions, search qualifiers, `study_summary`. Works on its own.
2. Listening cards, after the audio-recordings work exists (`wm-audio://`, word timings).
3. The daily notification, after the reminders work.
4. The locked and Personal rules, built with whichever of those lands later.
5. The Obsidian SR import step, with or after the importers work.

## Constraints

- New dependency: the `rs-fsrs` crate (open source, MIT). Pinned version; scheduling tests with fixed inputs and expected due times.
- No network use; FSRS runs on the device.
- Tests use temp vaults.

## Left to the builder

- The exact word-alignment method for scoring dictation.
- Session animations and the summary's layout.
- How the duplicate-front mark looks in the editor.
