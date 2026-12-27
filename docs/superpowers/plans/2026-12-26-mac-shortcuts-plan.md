# Shortcuts Actions for the Mac Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Six actions in Apple's Shortcuts app, Spotlight and Siri: Add to Waymark, Append to Note, Search Waymark, Get Note, Open Note, Open Today's Note.

**Architecture:** The action types are thin wrappers in the Mac app. What they do is in WaymarkKit, tested there against temporary vaults, and runs on the app's one open `Library`. Two new core calls each write a whole change to disk before they return, so an action that says it is done has saved the text.

**Tech Stack:** App Intents (part of macOS), Swift 6, WaymarkKit, Rust (`crates/core`, UniFFI). No new dependency.

**Spec:** `docs/superpowers/specs/2026-12-22-mac-shortcuts-widgets-design.md`, corrected together with this plan, and `docs/superpowers/specs/2026-12-22-shared-rules.md`, which wins. Mockup, read only: `docs/design/waymark/MacWidgets.dc.html`. (`Shortcuts.dc.html` is about keyboard shortcuts.)

**Relies on `backlinks-history` and `templates` being in `main`**, and `main` in this branch, before Task 3. Nothing here waits for any other plan. If a merge changed a name, use the new one.

**Left out:** widgets (they need signing), the `waymark://` scheme, and an action that deletes or trashes. **No iPhone task:** shared rules §8 keep Shortcuts actions on the Mac.

## Does it work in an unsigned app? Task 1 finds out

The design says App Intents "work unsigned". That isn't sure. I read this Mac's logs and files on 2026-12-26 (macOS 27.0.1, Xcode 26.6) and started nothing.

| Question | What is known | What isn't |
|---|---|---|
| Does Shortcuts list the actions? | Xcode writes them into `Contents/Resources/Metadata.appintents`. The system service `linkd` reads them from every app it knows. It contains the messages "Rejecting … is not trusted" and "Found non-unique bundle". | What makes an app trusted. All ten apps with actions in `/Applications` here are signed by a team, so there is no example. |
| Do they run in the app's own process? | By Apple's design yes: macOS uses the running app, or starts it. But **`linkd` refuses to register our app as running.** In the last 20 hours all 32 tries by our `Waymark` builds and all 40 by `WaymarkCheck` ended in "Rejecting invalid client due to requiresValidatedBundle". Chrome and OneDrive, signed by a team, had no refusal. | What follows. Perhaps nothing, perhaps the action fails, perhaps macOS starts a second Waymark, which then finds the vault in use. |
| What does an update do? | As far as I know (not checked here), a shortcut names an action by the app's bundle id and the action's type name. | Whether a new ad hoc signature matters. Whether a shortcut also keeps the team: then signing later would break the shortcuts people have. |
| What does a second copy do? | 23 copies with the id `app.waymark.mac` are registered on this Mac, all of them in build folders or the scratchpad. None is in `/Applications`. | Which one an action starts. A development build could open the real notes, so Task 2 comes before any action exists. |
| How long may an action take? | Nothing. | Task 1 measures it. The design waits up to 20 s. |
| macOS 15 and 26? | Nothing: this Mac runs 27. | Only another Mac shows it. |

The list of known actions is in a folder macOS keeps from us (`~/Library/Shortcuts/ToolKit`, "Operation not permitted"). Don't look for a way around that: a person looks in Shortcuts.

**If the answer is no,** stop after Task 1 and ask the user. The way out is signing with a Developer ID (99 dollars a year), which widgets need anyway. The code of Tasks 3 to 6 stays the same. Without signing, the only other door is a `waymark://add?text=…` link for Shortcuts' Open URLs. It returns nothing, and any web page could use it too.

## Which tasks run at the same time

| Row | Tasks | Files |
|---|---|---|
| A | **1** the question · **2** test builds keep to themselves · **3** two core calls | 1: scratchpad, the design. 2: `DataDir.swift`, `HelperTests.swift`, `WaymarkApp.swift` (one line), `project.yml`, `scripts/{smoke,package}.sh`, `README.md`. 3: `core/src/{add,lib,tools}.rs`, `core/tests/add.rs`, `ffi/src/lib.rs`, generated Swift |
| B | **4** what the actions do | `WaymarkKit/Actions.swift` and its tests, `Library.swift` (two lines), `Templates.swift` |
| C, if Task 1 says yes | **5** Add, Append and the pickers | `apple/Waymark/Intents/`, `WaymarkApp.swift`, `scripts/`, `ci.yml` |
| D | **6** Search, Get, Open, Today, phrases | `apple/Waymark/Intents/`, `scripts/check-intents.sh` |
| E | **7** docs, the whole check | `README.md`, the design |

Task 3 costs little if the answer is no. Nobody touches `vault.rs`, `sync.rs`, `index.rs`, `Browser.swift`, `StyledEditor.swift` or `App.tsx`.

**The smallest version worth releasing is after Task 5:** Add and Append. They catch the most, and neither gives a note's text to a shortcut. Task 6 adds the ones that read.

## Rulings

Decisions made without asking, with the cost where there is one.

**Saving**

1. **Each writing action is one core call that is on disk when it returns:** `add_note` makes the note in one save, `append_text` adds and saves under one lock. Typing waits for the half-second autosave; an action doesn't. If the save of an append fails, the action says so, but the text stays in memory and the autosave tries again. *Cost:* running the shortcut again can then add the text twice, which is better than not at all.
2. **Typing goes first.** Every action waits for the windows' queued typing (`drain`). An append reaches an open window as one change that can be undone, or after the typing in it (`noteReplaced`, which exists).
3. **An action waits up to 20 s for the notes to open.** If another app had them at launch, it tries once more by itself.
4. **A sync round that hangs is ended after 5 s,** because it holds the vault. *Cost:* the sync line can say "Sync failed" until the next round.
5. **Quitting waits for actions under way and starts no new ones,** within the 5 s that quitting allows today. *Cost:* a shortcut run at that moment fails. An action that didn't finish never said "done".

**What is written**

6. **The text stays exactly as given,** except that Windows and old Mac line ends become `\n`, which the Tauri editor counts on.
7. **The default title is the first line with words in it,** without leading `#`, at most 120 characters, cut at a space. The line also stays in the text. *Cost:* a one-line note says it twice.
8. **With a template:** its text first, then the given text on a new line; its tags and the given ones; its status. The title is the given one, else the text's first line, else the template's. A Personal template's note stays in Personal, as in the app. Agents' `create_note` does the same.
9. **Nothing to add is an error,** not an empty note: an empty clipboard is the usual cause. A title or a template is enough.
10. **A notebook or template that is gone is an error.** Inbox instead would show agents a note meant for Personal. *Cost:* the shortcut fails until someone picks another one.
11. A tag loses its `#`, and "bug, urgent" is two tags.

**Who sees what** (shared rules §4)

| | In pickers and Search | Get Note | Append |
|---|---|---|---|
| normal, Personal | yes | yes | yes |
| locked, also while unlocked | title, notebook, "Locked" | refused | refused |
| Trash, template | no | refused | refused |
| whiteboard, PDF, once they exist | yes | its text, which is empty | refused |

12. **A locked note is refused even while it is unlocked here.** The rule says "never text". Using the key would also restart the five minutes after which it locks again. *Cost:* no shortcut adds to a locked diary.
13. **No action asks first.** The design wants no question, none of the six deletes or replaces, and an append can be undone and is in Version History. Instead Get Note's description says that later steps can send the text anywhere. Shortcuts has its own question before a shortcut shares data; Task 7 has a person look whether it comes. *Cost:* a downloaded shortcut that you run can read every note that isn't locked, Personal ones too. That is the approved rule ("the user's own automation"), and the README says it.
14. **Actions that read or open need an unlocked Mac** (`.requiresAuthentication`). Add and Append don't: they show at most a title. *Cost:* a shortcut that reads notes at night can stop at a locked Mac.
15. **Titles don't leave the app unasked.** No phrase takes a note and nothing is donated, or the system would keep a list of titles.

**Titles**

16. **A shortcut keeps the note's id.** Two notes with one title stay two, told apart by the second line, "Work › api-design, edited 24 Dec 2026 at 09:40". A renamed note is still found. For one that is gone Shortcuts gets no note; if it goes between the choice and the run, the action says "No note called “X”."
17. **The picker finds letters without their accents, `đ` as `d` too,** and every word anywhere in the title. It shows 50 notes, the last edited first. *Cost:* Search Waymark is the app's own search, where `da` doesn't find "Đà".
18. **Search Waymark leaves out templates even when the query says `template:yes`.** Results come in the app's order: pinned, then last edited.

**The app**

19. **Only the real app opens the real notes by itself.** Debug builds get the id `app.waymark.mac.debug`, the name Waymark Debug and their own folder. Shortcuts can start an app without `--data-dir`, so the bundle id has to decide. *Cost:* to use a Debug build on your own notes you now pass `--data-dir`.
20. **Names are for good.** Renaming an action, parameter or entity breaks people's shortcuts. A script pins them. *Cost:* a bad name stays.
21. Two notebooks with one name are told apart by their path. Notebooks get no "Find" action: that is a non-goal.

**An older Waymark on another device** sees ordinary notes and ordinary text. Nothing new is stored. **Agents** get no new tool and see these notes by the rules they have.

## What else could be an action

Not built. "Lines" is the wrapper alone.

| Action | Takes |
|---|---|
| Note from a template | nothing: it is in Add to Waymark |
| Append to today's note | nothing: Open Today's Note returns the note. Without bringing the window forward: 10 lines on `makeTodaysNote` |
| Due date, reminder | 15 lines each: `Library.setDue` and `setReminder` exist. Search takes `due:today` already |
| Open the Journal | 10 lines after the journal plan, with a request like `openReminders` |
| Clip a link | 25 lines after the web clipper's Task 10 (`fetch`, then `save`). It waits for the network and must report progress |
| Export as PDF or HTML | 40 lines after the export plan. Locked notes refused. Today Get Note and Save File give the Markdown |
| Move to Trash | 15 lines with `requestConfirmation`; it needs a design |

## Global Constraints

- macOS 15 is the floor. WaymarkKit doesn't import AppIntents: the iPhone uses it, and actions are only read from the app target.
- Permanent names. Actions: `AddToWaymark(text, title, notebook, tags, template)`, `AppendToNote(note, text, newLine)`, `SearchWaymark(query, limit)`, `GetNote(note)`, `OpenNote(note)`, `OpenTodaysNote()`. Entities: `NoteEntity`, `NoteContents`, `NotebookEntity`, `TemplateEntity`.
- `EntityStringQuery` only. `EntityPropertyQuery` and `EnumerableEntityQuery` each add a "Find" action.
- Descriptions:
  - Add to Waymark: "New note from text, with title, notebook, tags and an optional template."
  - Append to Note: "Adds text to the end of a note, like a running log."
  - Search Waymark: "Finds notes and returns them for later steps: titles and notebooks, not their text."
  - Get Note: "Reads a note: title, text, tags, status, notebook and dates. Later steps can send them anywhere."
  - Open Note: "Shows a note in Waymark."
  - Open Today's Note: "Opens or creates the daily note."
- Errors:
  - "Waymark is still opening. Answer any prompt in Waymark, then try again."
  - "Waymark's notes are open in another app." · "Waymark is quitting. Try again."
  - "No note called “X”." · "“X” is in the Trash." · "“X” is a template."
  - "“X” is locked. Shortcuts can see only its title."
  - "There is no text to add." · "There is nothing to search for."
  - "That notebook is no longer here." · "That template is no longer here."
  - Anything else: `describe(error)`.
- Phrases: "New Waymark note", "Search Waymark", "Open today's Waymark note", each with `\(.applicationName)`.
- Tests use temporary vaults with the Keychain off. No check starts an app with the id `app.waymark.mac`. Before Task 2 is in, and for every Release build made for a check, pass `PRODUCT_BUNDLE_IDENTIFIER=app.waymark.mac.debug` to `xcodebuild`.
- After adding a Swift file to the app: `xcodegen --spec apple/project.yml --quiet`. After changing `crates/ffi`: `apple/scripts/build-core.sh`, and commit the generated Swift.
- `docs/design/` is read only. No emojis.
- Commits end with:
  ```
  Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>
  Claude-Session: https://claude.ai/code/session_016bGCFFdcqrCvn6udKqpBR6
  ```

## Review Focus

1. **An empty clipboard** becomes an error with words, never an empty note or a silent success (Task 4).
2. **An append to the note you are typing in:** both texts stay, and your next keystroke lands where you typed it (Task 4).
3. **Shortcuts run while Waymark opens, quits or hangs in a sync round:** saved, or an error; never "done" without the text on disk (Tasks 3, 4).
4. **A downloaded shortcut that searches `template:yes`, or that asks for a locked or trashed note:** no text (Task 4).
5. **Text from Windows, and Vietnamese typed as separate accents:** line ends and matches are right (Tasks 3, 4).

---

### Task 1: Does it work without a signature?

**Files:** the probe in the scratchpad, not in the repo. Modify: the design (Constraints, the App Intents line).

**Produces:** yes or no for Task 5, and answers for the table above.

- [ ] **Step 1: Write a probe app** of about 120 lines: id `app.waymark.intentsprobe`, name "Waymark Probe", macOS 15, one window, signed like `package.sh` does: `codesign --force --deep -s -`. At launch and at each action it adds a line to `~/Library/Application Support/app.waymark.intentsprobe/log.txt`: time, process id, path of the app, version, what ran, `NSApp.isActive`, number of windows. Actions: **Probe Write** (text; writes it, then returns it), **Probe Open** (an entity from an `EntityStringQuery` with two items of one title; `openAppWhenRun`), **Probe Slow** (waits 60 s, a line every 5 s). One phrase, "Write with Waymark Probe".
- [ ] **Step 2: Copy it to `/Applications`, open it once, quit it.** Read what the system said, with the full path, because `log` is also a zsh command:
  `/usr/bin/log show --last 5m --info --predicate 'process == "linkd"' | grep -iE "probe|trusted|non-unique|validatedBundle"`
- [ ] **Step 3: Five minutes for a person, first on their list.** In Shortcuts, search "Waymark Probe". Are the three actions there? If not, stop: the answer is no. Make three shortcuts, named like their one action, with the text "hello" and the second of the two items. Run each once.
- [ ] **Step 4: Run them from the command line** (`shortcuts run "Probe Write"`), and read `log.txt`:

| State | Has to be |
|---|---|
| the app is open | the same process id |
| the app is closed | one process. Note: is there a window, is it in front, does it stay? |
| closed, three runs at once | one process, three lines |
| told to quit half a second before | an error or a new process; every run that succeeded has its line |
| rebuilt with a new version and replaced, without opening Shortcuts | runs |
| a second copy with a higher version registered from the scratchpad | note which one runs |
| Probe Slow | how long until Shortcuts gives up |
| the chosen item is gone from the query | note the words Shortcuts shows; a silent success is a no |

- [ ] **Step 5: Decide.** Yes needs all of: listed, runs in the open app, never two processes, survives an update. If no, let the person sign the probe with their own development identity, if they have one, and repeat Steps 2 to 4 once: that shows whether signing solves it. Don't create a certificate.
- [ ] **Step 6: Write the answers into the design's Constraints line and the table of this plan,** remove the probe, its folder and its registration, ask the person to delete the three shortcuts, commit `docs: what App Intents do in an unsigned app`. On a no, report to the user and stop rows C and D.

### Task 2: Test builds keep to themselves

**Files:**
- Modify: `apple/WaymarkKit/Sources/WaymarkKit/DataDir.swift`, `apple/Waymark/WaymarkApp.swift` (the call), `apple/project.yml`, `apple/scripts/smoke.sh`, `apple/scripts/package.sh`, `README.md` ("Building the Mac app's core")
- Test: `apple/WaymarkKit/Tests/WaymarkKitTests/HelperTests.swift`

**Interfaces:** Produces `resolveDataDir(arguments:environment:bundleId: String? = nil) -> (url: URL, keychain: Bool)`. Nil means as today, so the iPhone's call stays as it is.

- [ ] **Step 1: Write the failing test**

```swift
@Test func onlyTheRealAppOpensTheSharedNotesByItself() {
    func at(_ args: [String], _ id: String) -> (url: URL, keychain: Bool) {
        resolveDataDir(arguments: ["Waymark"] + args, environment: [:], bundleId: id)
    }
    #expect(at([], "app.waymark.mac") == (URL(filePath: defaultDataDir()), true))
    let debug = at([], "app.waymark.mac.debug")
    #expect(debug.url.path.hasSuffix("/Library/Application Support/app.waymark.mac.debug") && !debug.keychain)
    #expect(at(["--data-dir", "/tmp/x"], "app.waymark.mac.debug") == (URL(filePath: "/tmp/x"), false))
}
```

- [ ] **Step 2:** `swift test --package-path apple/WaymarkKit --filter onlyTheRealApp`. Expected: doesn't compile, extra argument `bundleId`.
- [ ] **Step 3: Implement.** The app passes `Bundle.main.bundleIdentifier`. In `project.yml`, target `Waymark`: `WAYMARK_NAME: Waymark` in `base`, `CFBundleDisplayName: $(WAYMARK_NAME)`, and `configs: Debug:` with `PRODUCT_BUNDLE_IDENTIFIER: app.waymark.mac.debug` and `WAYMARK_NAME: Waymark Debug`.
- [ ] **Step 4: The scripts.** `smoke.sh` quits `app.waymark.mac.debug`; today it can quit the person's own Waymark. `package.sh` unregisters the build folder's app after copying it: `/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -u "$APP"`. README: without `--data-dir`, a Debug build has notes of its own; a Release build made to try something gets another id.
- [ ] **Step 5:** The test passes. Run `apple/scripts/smoke.sh`. Expected: "smoke: ok". `plutil -extract CFBundleIdentifier raw` on the built `Info.plist` gives `app.waymark.mac.debug` for Debug and `app.waymark.mac` for Release.
- [ ] **Step 6:** Commit `fix(mac): a test build never opens your notes by itself`.

### Task 3: Add and append in the core

**Files:**
- Create: `crates/core/src/add.rs`, `crates/core/tests/add.rs`
- Modify: `crates/core/src/lib.rs` (`mod add`, `pub use`), `crates/core/src/tools.rs` (`on_new_line` becomes `pub(crate)`), `crates/ffi/src/lib.rs`, the generated Swift

**Interfaces:**
- Consumes: `from_template`, `create_filled`, `create_complete_note`, `apply_edit_as`, `save`, `meta_of`.
- Produces, in the core and with the same names in the FFI:

```rust
/// A new note from a person's own automation.
pub struct AddNote { pub title: Option<String>, pub text: String, pub notebook_id: Option<String>,
                     pub tags: Vec<String>, pub template_id: Option<String>, pub date: String, pub time: String }
impl Vault {
    /// The user's note, made in one save. No title: the template's, or none.
    pub fn add_note(&mut self, n: &AddNote) -> Result<NoteMeta>;
    /// Adds at the end, by the user. On disk when it returns.
    pub fn append_text(&mut self, id: &str, text: &str, new_line: bool) -> Result<NoteMeta>;
}
```
  Swift: `Session.addNote(note: AddNote)`, `Session.appendText(id:text:newLine:)`.

- [ ] **Step 1: Write the failing tests** in `tests/add.rs`. "On disk" means: a second `Vault::open` on the folder, without `flush`, reads it.
  - `a_note_is_made_in_one_save`: title "Bug: login loop", text `"a\r\nb\rc"`, tags `["Bug", " bug"]`, notebook Work → on disk, body `"a\nb\nc"`, tags `["bug"]`, in Work, `agent` false, `history` has one entry.
  - `a_template_comes_first`: template `"# {{title}} {{date}}\n{{cursor}}"` with tag `daily` and status Active, text "steps", title "T" → `"# T 2026-12-26\nsteps"`, tags `["daily", "bug"]`, Active. With no title, the template's. A Personal template without a notebook: the note is in Personal. An unknown template or notebook: `Err(Invalid)` and still no note.
  - `append_goes_at_the_end`: new line on, `"a"` + `"b"` → `"a\nb"`, `"a\n"` → `"a\nb"`, `""` → `"b"`; off, `"a"` → `"ab"`; `"👋"` + `"é"` → `"👋\né"`. On disk each time.
  - `append_keeps_typing_that_was_not_saved_yet`: `apply_edit`, then `append_text`: both on disk.
  - `append_refuses`: locked with the key held and without, `NoteLocked`; Trash and template, `Invalid`; an unknown id, `NotFound`. Text, `updated_at` and `locked_away` stay as they were.
  - `a_failed_append_is_tried_again`: the notes folder read-only (`0o555`) → `Err`, `has_unsaved()`; writable again, `flush()` → on disk once.
- [ ] **Step 2:** `cargo test -p waymark-core --test add`. Expected: FAIL, no method `add_note`.
- [ ] **Step 3: Implement.** Check trashed, template and locked on `meta_of(id)` before the note is opened: opening a locked one uses its key. `apply_edit_as` leaves the note marked dirty; when `save` fails, put `id` back into `dirty`. If `whiteboards` or `pdf-highlights` is in `main`, refuse those kinds as well (`NoteMeta::is_note()`, `meta.pdf`) and add a row to `append_refuses`.
- [ ] **Step 4:** The tests pass, also `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings`. `apple/scripts/build-core.sh`, then `swift test --package-path apple/WaymarkKit`: PASS.
- [ ] **Step 5:** Commit `feat(core): add a note, or add to one, in one save`.

### Task 4: What the actions do

**Files:**
- Create: `apple/WaymarkKit/Sources/WaymarkKit/Actions.swift`, `apple/WaymarkKit/Tests/WaymarkKitTests/ActionTests.swift`
- Modify: `Library.swift` (two stored properties, `actions` and `closing`), `Templates.swift` (`opened` throws; `todaysNote` and `newNote` report as before)

**Interfaces:**
- Consumes: Task 3; `drain`, `noteReplaced`, `refresh`, `retryOpen`, `cancelSyncRound`, `openRequest`, `recentNotes`, `describe`.
- Produces:

```swift
/// In the words Shortcuts shows (Global Constraints).
public enum ActionError: Error, Equatable, CustomLocalizedStringResourceConvertible {
    case opening, inUse, quitting, noText, noQuery, noNotebook, noTemplate
    case noNote(String), inTrash(String), template(String), locked(String), failed(String)
}
public func firstLine(of text: String) -> String?                                  // ruling 7
public func notebookPath(_ id: String?, in books: [Notebook]) -> String            // "Work › api-design", "Inbox"
public func pick(_ notes: [NoteSummary], matching: String, limit: Int = 50) -> [NoteSummary]   // ruling 17

extension Library {                     // `named`: the title the shortcut has, for the error
    /// Waits for the notes, counts as under way, runs `body`.
    func action<T: Sendable>(within: Duration = .seconds(20), _ body: @MainActor () async throws -> T) async throws -> T
    public func addToWaymark(text: String, title: String?, notebook: String?, tags: [String], template: String?, now: Date = .now) async throws -> NoteMeta
    public func append(_ text: String, to id: String, named: String, newLine: Bool) async throws -> NoteMeta
    public func findNotes(_ query: String, limit: Int) async throws -> [NoteMeta]
    public func readNote(_ id: String, named: String) async throws -> NoteWithVersion
    public func requestNote(_ id: String, named: String) async throws              // sets openRequest
    public func makeTodaysNote(now: Date = .now) async throws -> NoteMeta          // finds or makes it, opens nothing
    public func notesForPicker(ids: [String]) async throws -> [NoteMeta]           // in this order, without those gone
    public func notesForPicker(matching: String?) async throws -> [NoteMeta]       // nil: the 50 last edited
    public func whenOpen() async throws                                            // for the notebook and template pickers
    public func closeActions() async                                               // quitting: ruling 5
    public func reopenActions()
}
```

- [ ] **Step 1: Write the failing tests**
  - `addsANoteWithItsFirstLineAsTitle`: `"\n## Login loop\n\nsteps"`, tags `["#Bug, urgent"]` → title "Login loop", body unchanged, tags `["bug", "urgent"]`, not an agent's, in `allNotes`.
  - `firstLineIsATitle`: a line of 200 characters is cut at a space within 120; one without a space at 120 whole characters; `"  \n"` is nil; `"#tag"` stays.
  - `nothingToAddIsSaid`: `""` and `" \n"` throw `.noText` and make no note; a title or a template alone makes one. `append("")` throws it too; `append("\n")` adds a line.
  - `aPlaceThatIsGoneIsSaid`: a deleted notebook `.noNotebook`, a former template `.noTemplate`; no note is made.
  - `appendGoesAfterTheTyping`: note "one" open in `b`; `b.type(text: "one two", in: id)`, then `append("log", …)` → the core has `"one two\nlog"`; `b.pendingReload?.text` is that; after `acceptReload`, `b.edit(text: "one two\nlog!")` gives exactly that.
  - `aLockedNoteGivesOnlyItsTitle`: locked, with and without the keys: `readNote` and `append` throw `.locked("Diary")`; `notesForPicker` and `findNotes("Diary")` have it; the text is as before.
  - `trashAndTemplatesStayOut`: from both pickers and from `findNotes`, also for `"template:yes standup"`; `readNote` throws `.inTrash` and `.template`; a purged id `.noNote("Old")`.
  - `findsVietnamese`: "da nang", "Đà Nẵng", "NANG" and the decomposed form each find "Kế hoạch Đà Nẵng"; "nang da" too; "xa nang" doesn't.
  - `tenThousandTitlesAreQuick`: `pick` over 10,000 summaries under 200 ms in a debug build, at most 50 results, the last edited first.
  - `aShortcutKeepsTheNote`: two notes "Log" by id give two; after a rename the id gives the new title.
  - `waitsForTheNotes`: an `addToWaymark` started before `open` finishes after it. A library that never opens, within 200 ms: `.opening`.
  - `triesAgainWhenTheOtherAppIsGone`: a `VaultStore` holds the folder: `.inUse`. Released: the same call works, and `phase` is `.ready`.
  - `quittingWaitsForActions`: `closeActions()` returns after an action under way has saved; one asked for then throws `.quitting`, as does one still waiting for the notes; after `reopenActions()` it works.
  - `todayIsMadeOnce`: `makeTodaysNote` twice gives one id; a failure throws and leaves `actionError` nil, so no alert waits in the window.
- [ ] **Step 2:** `swift test --package-path apple/WaymarkKit --filter ActionTests`. Expected: doesn't compile.
- [ ] **Step 3: Implement.** Every function goes through `action`, which: throws if `closing`; with `.vaultInUse` calls `retryOpen()` once; looks at `phase` and `closing` every 100 ms; after 5 s in `body` calls `cancelSyncRound()` from a task of its own; turns every other error into an `ActionError`. `pick` folds with `.caseInsensitive`, `.diacriticInsensitive`, `.widthInsensitive` and no locale, and `đ` to `d`, because Foundation doesn't. Search asks for the core's results, drops templates and trashed notes, then takes `limit`. `readNote` looks at `allNotes` before it opens the note, and at the note's own `locked` after.
- [ ] **Step 4:** The tests pass, and all of WaymarkKit's.
- [ ] **Step 5:** Commit `feat(kit): what Shortcuts can do with notes`.

### Task 5: Add to Waymark and Append to Note

**Files:**
- Create: `apple/Waymark/Intents/Entities.swift`, `apple/Waymark/Intents/Intents.swift`, `apple/scripts/check-intents.sh`
- Modify: `apple/Waymark/WaymarkApp.swift` (quitting), `apple/scripts/package.sh`, `.github/workflows/ci.yml`

**Interfaces:**
- Consumes: Task 4, and a yes from Task 1.
- Produces: `NoteEntity(_ meta: NoteMeta)` with `id`, and properties Title, Notebook (the path) and Locked; its second line as in ruling 16, "Locked" instead of the date for a locked note; an untitled note is "Untitled". `NotebookEntity`, second line its parents' path. `TemplateEntity`. Their queries call `notesForPicker`, or `whenOpen()` and then `library.notebooks` and `templateEntries`, matching with the folding of `pick`.

- [ ] **Step 1: Write the check that fails.** `check-intents.sh <Waymark.app>` reads `Contents/Resources/Metadata.appintents/extract.actionsdata` (JSON; `actions.<name>.parameters[].name`, `entities`) and compares it with the names in Global Constraints, written into the script. It prints what is missing or new and exits 1. For now it expects the two actions of this task and the three entities. Run it on a Debug build: FAIL, no such file.
- [ ] **Step 2: Implement.** The pattern for all six:

```swift
struct AppendToNote: AppIntent {
    static let title: LocalizedStringResource = "Append to Note"
    static let description: IntentDescription? = "Adds text to the end of a note, like a running log."
    static var parameterSummary: some ParameterSummary { Summary("Append \(\.$text) to \(\.$note)") { \.$newLine } }
    @Parameter(title: "Note") var note: NoteEntity
    @Parameter(title: "Text") var text: String
    @Parameter(title: "On a New Line", default: true) var newLine: Bool

    @MainActor func perform() async throws -> some IntentResult & ReturnsValue<NoteEntity> {
        .result(value: NoteEntity(try await library.append(text, to: note.id, named: note.title, newLine: newLine)))
    }
}
```
  Add's summary is the mockup's: "Add *Text* to Waymark as *Title* in *Notebook* with tags *Tags* from template *Template*". Only the text is required; Siri asks "What should the note say?". The text fields take several lines and connect to the step before.
- [ ] **Step 3: Quitting.** In `applicationShouldTerminate`'s task, `await library.closeActions()` before `recorder.stop()`. When the person chooses Cancel, `library.reopenActions()`.
- [ ] **Step 4:** `xcodegen`, a Debug build, `check-intents.sh`: "ok". If Xcode says "Metadata extraction skipped", add `- sdk: AppIntents.framework` to the target. CI runs the script after its `xcodebuild` line, `package.sh` before it makes the DMG.
- [ ] **Step 5: Try it with Waymark Debug,** which has notes of its own (Task 2). A person makes the mockup's shortcut once; then run it with `shortcuts run`, with the app closed, open, in First Launch, and while `waymark-mcp` holds that folder with the app closed. Read the notes with the build's `waymark-mcp --data-dir "$HOME/Library/Application Support/app.waymark.mac.debug"`.
- [ ] **Step 6:** Commit `feat(mac): add and append from Shortcuts`. **This can be released, with Task 7.**

### Task 6: Search, Get, Open, Today, and phrases

**Files:** Modify: `apple/Waymark/Intents/Entities.swift` (`NoteContents`), `Intents.swift`, `apple/scripts/check-intents.sh`. Create: `apple/Waymark/Intents/AppShortcuts.swift`.

**Interfaces:** Consumes Tasks 4 and 5. Produces the other four actions, `NoteContents: TransientAppEntity` (Title, Text, Tags, Status, Notebook, Created, Edited, Due) and `WaymarkShortcuts: AppShortcutsProvider`.

- [ ] **Step 1: Extend the script** to all names in Global Constraints and the three phrases (`autoShortcuts`). Run: FAIL, it names the four actions.
- [ ] **Step 2: Implement.**
  - Search: "Search Waymark for *Query*", limit 10, 1 to 200, returns `[NoteEntity]`.
  - Get: "Get *Note* from Waymark". Its text is the Markdown as it is stored. Status and Due can be empty. `NoteContents` used as plain text gives the title.
  - Open: "Open *Note* in Waymark", `requestNote`. Today: "Open today's note in Waymark", `makeTodaysNote`, then `library.openRequest`; returns the note.
  - These four have `authenticationPolicy = .requiresAuthentication`; Open and Today have `openAppWhenRun = true`.
  - After Open and Today, bring a main window forward as `MenuBarMenu.openMain` does. Without a visible one there is no `openWindow` here, so ask macOS to open the app again, which makes one: `NSWorkspace.shared.openApplication(at: Bundle.main.bundleURL, configuration: .init())`.
  - The phrases go to `AddToWaymark`, `SearchWaymark` and `OpenTodaysNote`.
- [ ] **Step 3:** The script says "ok". With Waymark Debug: Open Note with the app closed, all windows closed, the window minimised, and only the Quick Note panel open. Each time one window shows the note.
- [ ] **Step 4:** Commit `feat(mac): find, read and open notes from Shortcuts, Spotlight and Siri`.

### Task 7: Docs and the whole check

**Files:** `README.md`, the design (Status, calls made during the build).

- [ ] **Step 1: README,** a section "Shortcuts and Siri" after "Templates and Today's Note": what the six actions do; the clipboard bug example; Waymark has to be in Applications and opened once; who sees what, in the words of ruling 13; notes added to Inbox can be read by agents like any other. Known limits: rulings 3, 7, 12, 17 and what Task 1 found.
- [ ] **Step 2: Everything:** `cargo test --workspace`, clippy, `swift test --package-path apple/WaymarkKit`, `apple/scripts/smoke.sh`, a build of `WaymarkPhone` (`-destination 'generic/platform=iOS Simulator'`), `apple/scripts/package.sh 0.0.0-check`. Don't start the packaged app; it has the real id.
- [ ] **Step 3:** Commit `docs: Shortcuts and Siri`.

## Only a person can check

Windows and Linux: nothing changes there. On the Mac:

1. **First, before anything else is built:** Task 1, Step 3, five minutes in Shortcuts.
2. The app from the DMG in `/Applications`: are the actions there before it was opened once? After? The mockup's shortcut on a keyboard shortcut, with Waymark closed, open, and while you type in that note.
3. The old builds that share the app's id. List them with `lsregister -dump`, and unregister each `Waymark.app` outside `/Applications` with `lsregister -u <path>`. Deleting the build folders does the same.
4. A shortcut with Get Note and then Get Contents of URL: does Shortcuts ask before the text leaves the Mac, and in what words? If it never asks, tell the user before release.
5. A cold start where the Keychain asks for the sync key: the action's error, then the same shortcut again.
6. The pickers with your real notes and Telex; two notes with one title; a shortcut whose note was renamed, trashed, deleted.
7. Spotlight and Siri with the three phrases, also on a Mac set to Vietnamese, and from the lock screen.
8. An update from one release to the next, with the shortcuts made before.
9. A Mac with macOS 15 and one with 26: Task 1's probe, then 2.
