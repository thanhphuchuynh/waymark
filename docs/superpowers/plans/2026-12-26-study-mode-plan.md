# Study Mode Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Lines `front :: back` in notes tagged `#flashcards`, and lines of recordings, become cards that come back when they are about to be forgotten, on every computer.

**Architecture:** A card is only a line of text; the index caches the lines with their due dates. Answers go into a log, one hidden Loro document a month, which syncs like a note. Schedules are computed from it, so two devices with the same log agree. The session runs in the core; the apps draw it.

**Tech Stack:** what is there, and one new crate, `rs-fsrs`.

**Spec:** `docs/superpowers/specs/2026-12-22-study-mode-design.md`, corrected together with this plan, and `2026-12-22-shared-rules.md`, which wins where they differ. Mockup, read only: `docs/design/waymark/MacStudy.dc.html`.

**Relies on these being in `main`**, and `main` in this branch, before Task 1: `backlinks-history` (the `unsent` list, pending updates, `purged`), `templates`, `tables-mac`. Task 16 also needs `importers`. If a name changed in the merge, use the merged one.

## Releases, and which tasks run at the same time

**Release 1 is Tasks 1–11: text cards on the Mac, Windows and Linux,** useful alone. Release 2 is listening cards, the daily notification and Obsidian's progress. Task 18, the iPhone, waits.

Tasks in one row share no file (each lists its own), so `vault.rs`, `sync.rs`, `StyledEditor.swift` and `App.tsx` have one task at a time. Merge a row before the next. The lead first commits the `mod` lines with empty files.

| Row | Tasks |
|---|---|
| A | **1** card lines · **2** scheduler |
| B | **3** the log |
| C | **4** cards in the index, and what is the same card |
| D | **5** sessions, counts, settings, search |
| E | **6** agents and runtime · **7** FFI and Kit · **8** Tauri: commands and session |
| F | **9** Mac screens · **10** Tauri: sidebar, labels, settings |
| G | **11** docs and check: release 1 |
| H | **12** listening in the core |
| I | **13** listening on the Mac · **14** in the Tauri app |
| J | **15** daily notification · **16** Obsidian's progress |
| K | **17** docs and check: release 2 |

## Rulings

**What a card is**

1. **Only notes tagged `#flashcards`, or a sub-tag such as `flashcards/ets`, have cards.** Templates, trashed and locked notes have none. *Cost:* a forgotten tag means no cards; the note offers "Use for Study".
2. **The separator is `::` or `:::` with a space on both sides;** the first one splits the line. It doesn't count inside inline code, `[[…]]` or a link. A formula has no separator in it, so `fee $5 :: phí 5$` is a card and `$a :: b$ :: c` splits at its first `::`. Lines in fences, `$$` blocks (`$$a :: b$$` on one line too), front matter, quotes, headings and tables (starting with `|`) are never cards. So `std::fs`, `{{c1::x}}` and a Rust fence make no cards. List marks and check boxes are left off. *Cost:* Obsidian's `front::back` without spaces isn't a card.
3. **The core alone reads card lines.** Both editors ask it with `note_cards(id)`. *Cost:* labels appear half a second after typing stops.
4. **A note without the tag looks exactly as today,** and no ids, dates or comments are ever written into a text. *Cost:* a card can only be known by its words, rulings 5–9.

**What is the same card**

5. **A card is its words.** Its key is the first 8 bytes of SHA-256 over the asked and the answered side (NFC, lowercase, single spaces); for a listening card the asked side is the recording and its times, without the label. Unlike in the design, the note isn't part of it. So a card moved to another note, pasted next week, imported again or restored has its history without any work. *Cost:* the same words in two notes are one card, asked once.
6. **An edited line keeps its history.** The index knows each note's cards as they last *settled*. New lines are paired with settled ones that are gone from the note, one to one: first the same asked side, then the same answer, then the closest with at least 0.6 of their letter pairs in common, and at least 0.4 on each side. An answer that another card of the note has too, such as "on", counts only if the asked sides are at least 0.5 alike, or one holds the other as whole words (`go` and `**go** (went, gone)`): a wrong history hides a word for weeks, a lost one costs a few answers. The log gets a link, old key → new key. *Cost:* a line with both sides rewritten, or edited while the tag was off, is a new card.
7. **Settling waits until the note is untouched for one minute,** or Study opens, the note is locked or Waymark quits. Until then lines are compared with the settled words, not with the last key pressed, so `apple :: quả táo` typed over into `banana :: quả chuối` doesn't inherit by way of `banana :: quả táo`. *Cost:* after a minute's pause between the halves it does.
8. **A copied line starts its own card.** The old words are still in the note, so nothing is linked. A line reworded in a duplicated note does take the history: one too many is better than one lost. *Cost:* that card may come late once.
9. **A card's history is every answer to its key and to all keys that lead to it.** An offline answer to the old wording that arrives a week after the correction still counts. *Cost:* a recursive query per changed card.
10. **The text on the card is always the note's text of this moment.** The log and the session hold keys only. An answer names the key it is for; if that isn't the card on show any more, nothing is recorded and the new text is shown. *Cost:* one more key press.

**The log**

11. **Answers aren't kept in the note.** 100 a day for five years are 182,500. In a note, each save while typing would write them again, and version history and agent undo would have to skip them. *Cost:* the log has to be hidden wherever notes are listed.
12. **One hidden Loro document per month,** `notes/study-2026-12.loro`, synced as `note:study-2026-12`. An older Waymark would skip a new kind of key, yet its snapshots would claim to hold it, and a device starting from one would never get the answers. *Cost:* an older Waymark lists one empty note a month ("Study answers 2026-12", dated 1970, so at the bottom).
13. **An entry is 14 to 21 packed bytes:** kind, key, seconds, the time zone's offset, for listening the words right and asked. Estimate: 30 to 60 bytes with Loro's own, so 90 to 180 KB a month and at most 11 MB after those five years; only the current month is written while studying. Task 3 measures it. *Cost:* device and typed words aren't kept, so later statistics can't use them.
14. **Two devices, one day, both offline: the logs are joined.** Each entry is a list element, so it counts once, however often it arrives. Order is by time, then grade. Undo removes the element. *Cost:* a card answered on both counts both answers, as both happened.

**When it comes back**

15. **`rs-fsrs`, pinned.** From memory (this plan was written without a network): MIT, by open-spaced-repetition, 1.2.x, a few hundred lines, FSRS-5 with 19 default weights; needs `chrono`, which is in `Cargo.lock` already; `FSRS::new(Parameters).next(card, now, rating)`. Task 2 checks this first; the fallback is the formulas themselves, about 80 lines behind the same functions. *Cost:* the short steps are the crate's (about 1, 5 and 10 minutes), not the design's.
16. **A study day ends at 4 in the morning,** where the person is. An entry has its time zone's offset, so its day is the same on every device. The scheduler counts study days: studied late on Monday, a one-day card is due all Tuesday. *Cost:* the hour can't be set.
17. **A wrong clock can't remove or freeze a card.** An answer is dated `now`, or one second after the card's last counted answer if that is later, up to a day ahead. An entry more than a day ahead of this device's clock is left out until its day comes. *Cost:* that card is asked again.
18. **Nothing is random:** no fuzz, so devices agree. Stability and difficulty are rounded to 4 decimals after each answer, so processors can't drift apart. *Cost:* cards learnt together come back together.
19. **20 new cards a day,** counted from the first answers of this study day on all devices. *Cost:* two offline devices can each start 20.

**Who sees it**

20. **A locked note has no cards, also while it is open.** The design's study in memory needs a second path for every query. Locking overwrites the words in the index, as for search. The log keeps dates and 8 bytes of a hash per card, against which a reader of the vault's files could test guesses. Remove Lock brings all back. *Cost:* what is locked can't be studied.
21. **Personal cards are studied like any other;** agents get neither them nor a count with them. *Cost:* agent and sidebar can show different numbers.
22. **Agents may write cards, and see answers, as both are the note's text.** They get counts through `study_summary`, no results per card, and can't answer or change settings. *Cost:* "which words do I keep missing?" can't be asked.
23. **Deleting a note for good leaves its entries in the log:** bytes without words. *Cost:* they stay as long as the vault.

**The screens**

24. **One session per vault, in the core,** not once in Swift and once in TypeScript. Answers are saved within half a second, so stopping loses nothing. *Cost:* a second window joins it.
25. **Making listening cards is for the Mac only.** The Tauri app has neither player nor transcripts; Task 14 adds what studying needs. *Cost:* on Windows and Linux you can't make them.
26. **Left out:** resetting a card, statistics, studying ahead, the mark for duplicate lines, Make Card from Selection in the Tauri app, pictures and formulas in cards on the Mac. *Cost:* those show as text.

## Older Waymark on another device, and the iPhone until its task

Card lines are text to it, and month documents sync through it whole, shown as in ruling 12. If one is trashed, deleted or locked there, this version ignores the mark, takes it off the list of deleted notes and sends it again. A card line edited there is paired here like any other.

## Global Constraints

- Study changes a note's text only by the two Make commands and the Obsidian import.
- `study-` ids are visible nowhere: lists, search, counts, Trash, export, Spotlight, backlinks, agents.
- Time comes as an argument or from `Vault::clock()`. No test sleeps.
- Tests use `tempfile` vaults and fakes; never the person's vault, the keychain, the network, the camera or the microphone. Never launch the Mac app as `app.waymark.mac`.
- Index `VERSION` is `main`'s plus one at the merge, held to a hash of `SCHEMA` by a test (add it if no other plan has). Tables start with `study_`; `cards` is the whiteboards'.
- Typing in a note with 5,000 cards: at most 10 ms more per edit. Counts: at most 20 ms with 20,000 cards.
- Exact copy: "Study", "Decks", "Use for Study", "6 cards · 4 due", "Study 4 Cards", "Due", "New", "in 4 days", "in 1 day", "3 of 16", "End Session", "Show Answer", "Again", "Hard", "Good", "Easy", "1 min", "3 days", "Listening card · Type what you hear", "What you typed", "What was said", "11 of 12 words right", "16 cards due", "1 card due", and what tasks quote.
- Checks: Rust `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`. Kit `swift test --package-path apple/WaymarkKit`. Mac `xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark build -quiet`, the phone with `-scheme WaymarkPhone -destination 'generic/platform=iOS Simulator'`. Tauri `pnpm --dir app test && pnpm --dir app build`. After `crates/ffi` changes `apple/scripts/build-core.sh`; after new Swift files `xcodegen --spec apple/project.yml --quiet`.
- Interfaces leave out visibility: `pub` for what is used outside the core, else `pub(crate)`.
- No emojis except 🎧 in a listening card's label. Comments say why. Commits end with the session's two trailers.

## Review Focus

1. **Lost history** (Tasks 3, 4): every case of rulings 5 to 9, the same edit on two devices.
2. **Two devices** (Tasks 2, 3): any order of arrival gives the same entries and due dates, in two time zones.
3. **A stale card** (Task 5): changed, deleted, locked or answered elsewhere while on the screen.
4. **Words that must not leak** (Tasks 3, 4, 6): locked and Personal notes in `study_` tables, on disk, in counts, notifications and tools.
5. **People who don't study** (Tasks 1, 9, 10): not a pixel, no measurable time.

---

### Task 1: Card lines

**Files:** `crates/core/src/cards.rs`, with its tests.

**Interfaces:**
```rust
struct CardKey([u8; 8]);
struct Clip { hash: String, start_ms: u32, end_ms: u32 }
struct CardLine { end: usize /* of the line, bytes */, colons: Range<usize>, ask: String, answer: String, both: bool, clip: Option<Clip> }
struct Card { key: CardKey, ask: String, answer: String, clip: Option<Clip>, back: bool /* the second of `:::` */ }
fn card_lines(body: &str) -> Vec<CardLine>;
fn cards(body: &str) -> Vec<Card>; // in note order, each key once
impl CardLine { fn cards(&self) -> impl Iterator<Item = Card>; } // one, or two for `:::`
fn clip(side: &str) -> Option<Clip>;
fn loose(side: &str) -> String;
fn is_deck(tags: &[String]) -> bool;
/// Old and new keys that are one card. `shared`: whether a card that stayed in the note has this answer, as `loose` makes it.
/// `own`: all keys that lead to a key. `has_history`: of the key or of one that leads to it.
fn pair(gone: &[Card], new: &[Card], shared: impl Fn(&str) -> bool, own: impl Fn(CardKey) -> HashSet<CardKey>, has_history: impl Fn(CardKey) -> bool) -> Vec<(CardKey, CardKey)>;
```

Rules: walk with `links::prose_lines` and `code_spans`. `$…$` hides no separator: `fee $5 :: phí 5$` is a card. `$$a :: b$$` alone on a line isn't. A trailing HTML comment isn't part of the answer. A front that is only `[label](wm-audio://<64 hex>#t=a,b)` with `a < b` is a listening card; `:::` there makes one card, not two; a wrong time makes a text card. A new line whose words have a history of their own pairs only with a gone card that they led to (an old version restored).

- [ ] **Step 1: Write the failing tests:** `lines_that_are_cards` and `lines_that_are_not` (ruling 2's cases, `::1`, `a::b`, `:: b`, `a ::`, `a :::: b`, a tab, Vietnamese); `front_matter_is_only_at_the_top`; `both_ways_makes_two_keys`; `a_key_ignores_case_spaces_and_unicode_form`; `a_label_is_not_part_of_the_key`; `a_typo_pairs` (front, back, both by one letter); `another_card_does_not_pair` (apple and banana); `pairs_are_one_to_one` (five lines corrected at once); `a_restored_line_pairs_with_what_came_from_it`; `a_known_line_does_not_take_a_strangers_history`.
- [ ] **Step 2:** `cargo test -p waymark-core cards`: FAIL.
- [ ] **Step 3: Implement.** Likeness is Dice's over letter pairs, ten lines. `// ponytail: each with each up to 40,000 pairs; beyond that the 50 new ones around the place of its asked side in sorted order, and the 50 around its answer's (with one answer for all, the asked side's read backwards)`.
- [ ] **Step 4:** Rust checks PASS. **Commit** `feat(core): read flashcards from note lines`.

### Task 2: The scheduler

**Files:** `crates/core/src/schedule.rs`, `crates/core/Cargo.toml`, `Cargo.lock`.

**Interfaces:**
```rust
enum Grade { Again = 1, Hard, Good, Easy }
enum Wait { Minutes(u32), Days(u32) }
enum Due { At(i64) /* s */, Day(i32) /* study day */ }
struct Answer { at: i64, off: i8 /* quarter hours */, grade: Grade }
struct Seed { due_day: i32, interval: u16, ease: u16 } // Task 16
struct CardState { stability: f64, difficulty: f64, due: Due, learned: bool, first_day: i32, last: i64 }
fn study_day(at: i64, off: i8) -> i32;
fn replay(seed: Option<Seed>, answers: &[Answer], now: i64, retention: f64) -> Option<CardState>;
fn choices(state: Option<&CardState>, at: i64, off: i8, retention: f64) -> [Wait; 4];
```

- [ ] **Step 1: Check the crate** and write what you find into ruling 15: licence file, `cargo tree -p rs-fsrs`, lines of code, last release, fuzz off, the short steps, the weights, and that `next` gives the values of FSRS's published example. Pin with `=`. If a check fails, take the fallback.
- [ ] **Step 2: Write the failing tests:** `known_answers_give_known_days`; `order_of_arrival_does_not_matter`; `a_day_ends_at_four` (3:59 and 4:01, offsets +7, −8, +5:45); `late_monday_is_due_all_tuesday`; `flying_west_is_not_a_negative_day`; `answers_from_the_future_wait` (24 h and a second ahead), and count on their day; `a_short_step_is_due_at_its_minute`; `choices_are_what_replay_then_says` for 200 made-up histories; `better_grades_never_come_sooner`; `retention_moves_every_date`.
- [ ] **Step 3:** `cargo test -p waymark-core schedule`: FAIL.
- [ ] **Step 4: Implement.** Sort by `(at, grade)`. Give the crate midnight UTC of the study day as its time. A wait under a day makes `at + wait`, else study day + days. Nothing outside this file names `rs_fsrs` or `chrono`.
- [ ] **Step 5:** Rust checks PASS. **Commit** `feat(core): schedule cards with FSRS`.

### Task 3: The log

**Files:** `crates/core/src/study_log.rs`, `vault.rs`, `sync.rs`, `index.rs`, `crates/core/tests/study_log.rs`.

**Interfaces:**
```rust
enum Entry { Answer { key: CardKey, a: Answer, words: Option<(u8, u8)> }, Link { old: CardKey, new: CardKey, at: i64 }, Import { key: CardKey, seed: Seed } }
fn is_log(id: &str) -> bool; // starts with "study-"
struct LogPlace { doc: String, bytes: Vec<u8> }
impl Vault {
    fn log(&mut self, e: &Entry) -> Result<LogPlace>;
    fn unlog(&mut self, p: &LogPlace) -> Result<()>;
}
```
Index: `study_docs(id)`, `study_answers(doc, key, at, off, grade, right, asked)`, `study_links(doc, old, new)`, `study_seeds(doc, key, due_day, interval, ease)`, each indexed by key.

Rules:
- The document has the `meta` a note needs (`id`, both dates 1, the title of ruling 12), and a root list `log` of binary values. A device makes this month's (UTC) when it first needs it; two made apart merge, as root containers go by name.
- An entry of unknown kind or length is skipped and stays in the document.
- `log` marks the document dirty and unsent; autosave writes it, as for typing.
- A month file that can't be read is never written over: answers go to `study-2026-12-2`.
- `index_note` for a log id replaces that document's rows and never makes a `notes` row. `Index::ids` and `mark_all_unsent` include `study_docs`, or a new sync folder would get no history.
- `purge_deleted` skips log ids: it takes the id off the `purged` list, forgets what was sent of it and marks it unsent. Trashed, locked and template marks on it are ignored.

- [ ] **Step 1: Write the failing tests:** `an_entry_packs_and_unpacks`; `an_unknown_entry_survives`; `answers_survive_a_restart`, and a deleted index; `two_offline_devices_join_their_answers` (same card and month, both orders, twice: equal rows, each once); `an_undone_answer_is_gone_everywhere`; `a_month_document_is_never_a_note` (every public list and count, search, export, `missing_media_text`); `a_new_sync_folder_gets_the_log`; `a_device_that_starts_from_a_snapshot_has_the_log`; `an_older_waymark_cannot_delete_the_log` (trash, purge, lock and template marks); `studying_moves_no_note` (`updated_at`, history and `unsent` of the note stay); `a_damaged_month_is_left_alone`; `a_month_of_answers_stays_small` (3,000 answers in 30 openings: at most 180 KB, and at most 5 ms per answer).
- [ ] **Step 2:** `cargo test -p waymark-core --test study_log`: FAIL.
- [ ] **Step 3: Implement,** and write the measured bytes per answer into ruling 13 and the design.
- [ ] **Step 4:** Rust checks PASS. **Commit** `feat(core): a synced log of study answers`.

### Task 4: Cards in the index, and what is the same card

**Files:** `crates/core/src/study.rs`, `index.rs`, `vault.rs`, `crates/core/tests/study.rs`.

**Interfaces:**
```rust
impl Vault {
    /// Writes links for notes untouched for a minute, or for all.
    fn settle_cards(&mut self, all: bool) -> Result<()>;
    fn note_cards(&mut self, id: &str) -> Result<NoteCards>;
}
struct NoteCards { deck: bool, version: String, cards: u32, due: u32, lines: Vec<LineCard> }
struct LineCard { colons: (u32, u32), end: u32 /* UTF-16 */, label: CardLabel }
enum CardLabel { New, Due, In { days: u32 }, None /* a copy of an earlier line */ }
```
Index: `study_cards(note, key, was, ask, answer, back, due_at, due_day, learned, first_day, PRIMARY KEY(note, key))`, `study_settled(note, key, ask, answer)`, `study_open(note PRIMARY KEY, at)`. `was`: the settled card whose history the row has.

Rules:
- For a deck note `index_note` writes only the rows that differ, pairs as in ruling 6 and puts the note into `study_open`. A note that stops being a deck (tag, Trash, template, lock) is settled, then loses its rows.
- A row's state is `replay` over the answers of all keys that reach `key` or `was`, by a recursive query with `UNION`, which ends in loops.
- Settling writes a link only when the old key's family has an answer or a seed, and only once. The current cards are then the settled ones, and the note leaves `study_open`.
- When a month document changes, only cards whose family has rows that differ are computed again. In an index made new the current lines are the settled ones; the links are in the log.
- Locking uses the delete-and-scrub of `delete_rows`.

- [ ] **Step 1: Write the failing tests.** Each answers a card, does something, and checks the due date:
  - `a_typo_keeps_the_history`, also with the index deleted a minute later, with Waymark closed at once, and on a second device;
  - `history_follows_the_words`: to another note, cut and pasted after settling, restored from version history, trashed and restored, imported again, tag removed and added, lock and Remove Lock;
  - `typing_over_a_card_makes_a_new_one` (each keystroke as its own edit); `a_copied_line_is_new`;
  - `the_same_typo_fixed_on_two_devices`, `front_here_and_back_there`: one card with all answers;
  - `an_answer_to_the_old_words_arrives_later`; `links_in_a_circle_end`;
  - `an_agents_edit_counts_the_same`; `a_renamed_link_in_a_card_keeps_it`; `never_answered_cards_write_nothing`;
  - `a_locked_note_leaves_no_words`: search the index file's bytes for them;
  - `labels_are_where_the_text_is`, after emoji too; `:::` shows the sooner of its two;
  - `typing_among_5000_cards` (`#[ignore]`, release).
- [ ] **Step 2:** `cargo test -p waymark-core --test study`: FAIL.
- [ ] **Step 3: Implement. Step 4:** Rust checks PASS. **Commit** `feat(core): cards keep their history through edits`.

### Task 5: Sessions, counts, settings, search

**Files:** `crates/core/src/study.rs`, `workspace.rs`, `query.rs`, `index.rs`, `crates/core/tests/study_session.rs`.

**Interfaces:**
```rust
struct StudyCounts { due: u32, decks: Vec<Deck> }
struct Deck { notebook_id: Option<String>, due: u32 } // with its sub-notebooks; only decks with cards
enum StudyScope { All, Notebook(Option<String>), Note(String) }
struct StudyCard { key: String, note_id: String, note_title: String, deck: String, ask: String, answer: String, clip: Option<Clip>, is_new: bool, next: [Wait; 4] }
struct StudyStep { title: String, at: u32, of: u32, card: Option<StudyCard>, can_undo: bool, summary: StudySummary }
struct StudySummary { answered: u32, again: u32, next_day: Option<i32> /* days from today */ }
struct StudySettings { retention: u8 /* 80–95 */, new_per_day: u16 /* 0–200 */, remind_at: Option<u16> /* minutes */ }
impl Vault {
    fn study_counts(&mut self) -> Result<StudyCounts>;
    fn study_start(&mut self, scope: StudyScope) -> Result<StudyStep>;
    fn study_step(&mut self) -> Result<StudyStep>;
    fn study_answer(&mut self, key: &str, grade: Grade, words: Option<(u32, u32)>) -> Result<StudyStep>;
    fn study_undo(&mut self) -> Result<StudyStep>;
    fn study_skip(&mut self, key: &str) -> Result<StudyStep>;
    fn study_end(&mut self);
    fn cards_due_by(&self, at_ms: i64) -> Result<u32>; // Task 15
    fn study_tally(&self, notebook: Option<&str>) -> Result<(u32, u32, u32)>; // due, new, learned; for agents
    fn study_settings(&self) -> StudySettings;
    fn set_study_settings(&mut self, s: &StudySettings) -> Result<()>;
}
```

Rules:
- Due is `due_at <= now OR due_day <= today`, in this device's zone, each key once. Counts, and `NoteCards.due`, are due cards plus the new ones still allowed today.
- The queue holds keys only: due first, the most overdue in front; then new ones in note order, for `:::` all first sides before the second sides. A card due in minutes comes back then, or at once if nothing else is left. `of` counts cards, not turns.
- `study_step` reads the card again each time. A key that is gone gives the line that has its history. No such line, note locked or trashed, or answered elsewhere: next card.
- `study_answer` dates the answer by ruling 17, with `schedule::answer_time`, and passes the same time to `choices` for the buttons. Undo goes back through the whole session and shows that card again.
- Settings are one record under `study` in the workspace's `settings`. Values outside the range take the nearest. A new retention computes all cards again.
- `card:due`, `card:new`, `card:any` are qualifiers like `status:`.

- [ ] **Step 1: Write the failing tests:** `due_first_then_new_up_to_the_limit`; `the_limit_counts_other_devices`; `new_cards_come_again_after_four`; `again_comes_back_in_this_session`; `undo_five_times` (the log is as before); `a_card_edited_on_the_screen`, `… deleted`, `… locked`, `… answered on the other device`; `an_answer_for_another_key_is_not_kept`; `a_stopped_session_goes_on_later`; `a_clock_set_back`; `the_same_words_in_two_notes_are_asked_once`; `decks_add_up_their_subnotebooks`; `counts_in_two_time_zones`; `settings_sync_and_stay_in_range`; `card_qualifiers`; `counts_of_20000_cards` (`#[ignore]`, release).
- [ ] **Step 2:** `cargo test -p waymark-core --test study_session`: FAIL.
- [ ] **Step 3: Implement. Step 4:** Rust checks PASS. **Commit** `feat(core): study sessions, decks and settings`.

### Task 6: Agents and the runtime

**Files:** `crates/core/src/tools.rs`, `crates/core/tests/tools.rs`, `crates/runtime/src/lib.rs`, `crates/runtime/tests/`.

Rules: `study_summary(notebook?)` answers `Due: 12\nNew: 30\nLearned: 214` from `study_tally`, which skips notes `hidden_from_agents` hides; a hidden and an unknown notebook give the same error. It is in `READ_ONLY_TOOLS`. No tool finds a `study-` id. The description of `update_note` says how a card is written. The runtime calls `settle_cards(false)` in its 500 ms loop, at most every 10 seconds, and `settle_cards(true)` in `shutdown`.

- [ ] **Step 1: Failing tests:** `an_agent_gets_counts_only`; `personal_cards_count_only_with_the_setting`; `a_hidden_deck_answers_like_an_unknown_one`; `an_agent_cannot_read_the_log`; `a_minute_later_the_link_is_written` (runtime, test clock).
- [ ] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** The Rust checks PASS. **Commit** `feat(mcp): study_summary`.

### Task 7: FFI and Kit

**Files:** `crates/ffi/src/lib.rs`, `crates/ffi/tests/`; `apple/WaymarkKit/Sources/WaymarkKit/Study.swift`, `Sidebar.swift`, `Library.swift`, `TextCommands.swift`, `Tests/WaymarkKitTests/StudyTests.swift`; one line in `apple/Waymark/Style.swift` and in `apple/WaymarkPhone/LibraryView.swift` for the new sidebar item.

**Interfaces:** each `Vault` function of Tasks 4 and 5 on `Session`, with records of the same names. In Kit:
```swift
@MainActor public final class StudyModel: ObservableObject {  // published: step, revealed
    func start(_ scope: StudyScope) async; func reveal(); func answer(_ g: Grade) async
    func undo() async; func skip() async; func end() async; func noteChanged() async
}
func waitText(_ w: Wait) -> String  // "1 min", "3 days", "2 months"
func labelText(_ l: CardLabel) -> String?
func addCard(_ line: String, to text: String) -> TextCommand  // under "## Cards", made if missing
```
`SidebarItem` gets `.study` and `.deck(String?)`; `matches` answers false for both. The phone shows neither.

- [ ] **Step 1: Failing tests:** `answers_go_through_the_core` (ffi); in Swift: a double press answers once; no answer before reveal; `noteChanged` shows new words and hides the answer again; waits and labels; `addCard` with and without the heading, with a section after it, without a last newline.
- [ ] **Step 2:** FAIL. **Step 3:** Implement, build the core, `xcodegen`. **Step 4:** Rust, Kit, Mac and phone checks PASS. **Commit** `feat(kit): study model`.

### Task 8: Tauri: commands and session

**Files:** `app/src-tauri/src/study.rs`, `lib.rs`, `app/src-tauri/tests/`; `app/src/api.ts`, `app/src/lib/study.ts`, `app/src/components/StudyView.tsx`, `StudyView.test.tsx`, `app/src/test/fakeVault.ts`.

Rules: one command per function, with `with(…)`. `StudyView` takes the scope and `onClose`, and shows a card with `renderMarkdown`. Keys work on the view itself, focused when shown: Space or Enter reveals, 1–4 answer, `Mod-z` undoes, Esc ends; a held key counts once. Buttons show key and wait. Colours: Due `#a86a00`/`#f2b84b`, New `#1f7a3a`/`#5fd880`, wrong the theme's red; never colour alone. Progress is a `<progress>`; a live region says the new card. A failed command shows its error and keeps the card.

- [ ] **Step 1: Failing tests:** the keys; no grade before reveal; undo; the summary; `waymark://synced` reads the step again; an error keeps the card; HTML in a card is cleaned; each command on a temp vault.
- [ ] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** Rust and Tauri checks PASS. **Commit** `feat(app): study session`.

### Task 9: Mac screens

**Files:** in `apple/Waymark/`: `Study/StudyView.swift`, `Study/StudyPane.swift` (settings), `SidebarView.swift`, `RootView.swift`, `NoteDetailView.swift`, `Commands.swift`, `Settings/SettingsView.swift`, `Editor/StyledEditor.swift`, `Editor/MarkdownFragment.swift`.

Rules:
- Sidebar: "Study" with the count, under it "Decks". The main area then shows "Study 16 Cards", or "Nothing is due." and "Next cards tomorrow". A session takes the main area; Study returns to it after a look at a note.
- A deck note's toolbar has "6 cards · 4 due" and "Study 4 Cards"; another note's menu has "Use for Study", which adds the tag.
- Editor: 300 ms after typing, `noteCards`. If the version is still the text's, `::` turns to the secondary colour and `MarkdownFragment` draws the label after the line's end: not in `string`, so not selected or copied. No request without the tag.
- `⌘Z`: each answer registers with the window's `UndoManager`.
- "Make Card from Selection" in the editor's context menu: `- <selection> :: ` with `addCard`, caret at the end, and the tag.
- VoiceOver reads the labels, and the buttons with their waits. No animation.
- Settings › Study: "Remember at least" 80–95 %, "New cards a day".

- [ ] **Step 1: Failing tests** in Kit: a request is dropped when the text moved on; none without the tag.
- [ ] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** Kit and Mac checks PASS. Look at it under another bundle id with a temp vault. **Commit** `feat(mac): study cards`.

### Task 10: Tauri: sidebar, labels, settings

**Files:** `app/src/App.tsx`, `components/Sidebar.tsx`, `InfoPanel.tsx`, `SettingsPanel.tsx`, `EditorPane.tsx`, `lib/studyLabels.ts`, and their tests.

Rules: the sidebar mode `study` lists Study and the decks; `App.tsx` shows `StudyView` over the panes, once pending edits are saved. "Use for Study" and "Study 4 Cards" are in the info panel and the palette. Labels are CodeMirror widgets at the line's end (`side: 1`), mapped through changes until the core answers again. Settings › Study as on the Mac.

- [ ] **Step 1: Failing tests:** a label at each card line, none without the tag, none in copied text; an answer for an older version is dropped; decks and counts; starting saves first; settings keep their range.
- [ ] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** Tauri checks PASS. **Commit** `feat(app): decks and card labels`.

### Task 11: Docs and the whole check, release 1

- [ ] README: writing a card, Study, older Waymark, known limits (rulings 2, 6, 7, 20). `docs/architecture.md`: log, keys and links, in ten lines.
- [ ] All checks, the two ignored timings, and builds of `main` and this branch syncing one temp folder.
- [ ] **By hand on the Mac:** a few days of real cards with typos corrected; quit in the middle; dark mode; VoiceOver; Vietnamese input beside a label.
- [ ] **By hand on Windows and Linux:** keys 1–4, also on a French keyboard; Ctrl+Z; labels with an input method; a small window; sync with the Mac after both were offline.
- [ ] **Commit** `docs: study mode`.

---

### Task 12: Listening in the core

**Files:** `crates/core/src/dictation.rs`, `study.rs`, `vault.rs`, `crates/ffi/src/lib.rs`, tests.

**Interfaces:** `pub fn check_dictation(said: &str, typed: &str) -> Dictation`, `Dictation { said: Vec<Heard>, typed: Vec<Heard>, right: u32, total: u32, grade: Grade }`, `Heard { text: String, right: bool }`.

Rules:
- Case, punctuation, apostrophes, hyphens and Unicode form don't count. Some words have several readings, and one that stands on the other side counts: contractions (`it's`: it is, it has; `can't`: cannot, can not), numbers (`98`: ninety eight; `2026`: two thousand twenty six, twenty twenty six; single digits in a row), and `$ % & 3rd a.m.`. British and American spelling are different words.
- Alignment is the longest common row of words. `total` is the words said. All right and nothing extra gives Good; at least 80 % of said and extra words, Hard; else Again. Nothing typed is Again.
- `missing_media_text` ignores references with `#t=`: a card alone doesn't ask for a transcript. The clean-up of files still counts them, so the recording stays.

- [ ] **Step 1: Failing tests:** a table of 40 pairs, among them "Let me show you the laboratory analysis of our exploratory drilling." with one word wrong (10 of 11, Hard), a missing and a doubled word, all readings, only punctuation, Vietnamese; `a_card_asks_for_no_transcript`; `a_card_keeps_its_recording`.
- [ ] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** Rust checks PASS. **Commit** `feat(core): check dictation`.

### Task 13: Listening on the Mac

**Files:** Kit `AudioPlayer.swift`, `Study.swift`, tests; `apple/Waymark/Study/ListeningCard.swift`, `PlaybackPanel.swift`, `Editor/StyledEditor.swift`.

**Interfaces:** `AudioPlayer.play(hash:from:to:) async`; `func clip(_ line: Range<Int>, _ words: [Word], length: TimeInterval) -> (Double, Double)`; `func listeningLine(name:hash:clip:said:) -> String`.

Rules:
- The clip is the line with 0.3 s on each side, but never into a neighbour's word or past the end. Two decimals, always with a point. `]` in the name is escaped.
- "Make Listening Card" on a transcript line adds the card under "## Cards", and the tag, as one undo step. One that is there already is only selected. Absent in a locked note; without a transcript there is Transcribe, as today.
- The card plays when shown, unless the window is in the background. Space replays while the field is empty, ⌘R always; 0.75× stays for the session. Return checks; the core's grade is preselected, Return takes it, 1–4 choose another.
- Recording not here: "This recording isn't on this device yet." with "Skip"; it stays due. The transcript isn't needed any more.
- Playing stops with the card, the session or the window. A click on the line's 🎧 link plays the clip.

- [ ] **Step 1: Failing tests:** clips at the start, the end, among close words; the line for a name with `]` and in a comma locale; the clip stops at its end (fake player); keys in both states; skip keeps it due.
- [ ] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** Kit and Mac checks PASS. **Commit** `feat(mac): listening cards`.

### Task 14: Listening in the Tauri app

**Files:** `app/src-tauri/src/study.rs`, `lib.rs`, `tauri.conf.json`, `app/src/components/StudyView.tsx`, `api.ts`, `fakeVault.ts`, tests.

Rules: a command returns the recording's bytes with `tauri::ipc::Response`; the page plays them as a `Blob` in one `<audio>` (`media-src blob:` in the CSP), from start to end by `timeupdate`. (From memory: WebKitGTK can't play from a protocol like `wm-img`.) If the format can't be played, as on Linux without the AAC plugin: "This computer can't play this recording." with "Skip". Keys as in Task 13, replay `Mod-r` only inside the card. `// ponytail: whole recording in memory; ranges if long files hurt`.

- [ ] **Step 1: Failing tests:** play and stop with a fake `HTMLMediaElement`; missing and unplayable; Space in a filled field is a space; the marks; the command on a temp vault.
- [ ] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** Rust and Tauri checks PASS. **Commit** `feat(app): listening cards`.

### Task 15: The daily notification

**Files:** Kit `ReminderScheduler.swift`, tests; `apple/Waymark/Study/StudyPane.swift`; `app/src-tauri/src/reminders.rs`; `app/src/components/SettingsPanel.tsx`.

Rules: Settings › Study: "Remind me when cards are due", off; 19:00 when turned on, for all computers, as it syncs. The Mac plans 7 days ahead under ids `study.<date>`, each with `cards_due_by` for its time, and again after each session, sync and change; a day with none gets nothing. The Tauri app posts once a day while it runs. The text is only a number. A click opens Study.

- [ ] **Step 1: Failing tests** with the fake centre: seven days, none at zero, a new plan after a session, reminders untouched, off removes all; in Rust the timer posts once, also over a restart.
- [ ] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** all checks PASS. **Commit** `feat: a daily reminder to study`.

### Task 16: Obsidian's progress (after `importers`)

**Files:** `crates/core/src/import/`, `crates/core/src/study.rs`, `crates/core/tests/import_folder.rs`.

Rules: only in notes with `#flashcards`, in front matter or text; the note gets the tag. `<!--SR:!2026-12-30,12,250!2027-01-02,15,230-->` after a card or on the line below it leaves the text and becomes one `Entry::Import` per side. (Below is the default, I think; check.) Stability is the interval, difficulty `5 + (250 − ease) / 25` between 1 and 10, last seen is due minus interval. A seed counts only for a card without answers before it. A comment that can't be read stays in the text. Cards written without spaces are listed under things to check: "12 lines need spaces around `::` to be cards".

- [ ] **Step 1: Failing tests:** both places, both sides, a broken comment, a note without the tag (unchanged), a seed with later answers. **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** Rust checks PASS. **Commit** `feat(import): keep Obsidian's study progress`.

### Task 17: Docs and the whole check, release 2

- [ ] README, design and checks as in Task 11.
- [ ] **By hand on the Mac:** 50 cards from a real test recording: each clip whole, without its neighbour, at 1× and 0.75×; is the check fair; headphones pulled out; the notification with Waymark closed.
- [ ] **By hand on Windows and Linux:** does an `.m4a` play, in the `.deb` and the AppImage; clip edges by ear; the notification.
- [ ] **Commit** `docs: listening cards`.

### Task 18: iPhone (waits for the iPhone)

Needs only Tasks 7 and 13: Study in the library list, tap to reveal and four buttons, dictation above the keyboard, sound with the silent switch on, the notification.

- [ ] Write its steps when that work starts again.
