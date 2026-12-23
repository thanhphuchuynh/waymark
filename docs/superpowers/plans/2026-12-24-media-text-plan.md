# Text in images and recording with transcripts Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Words in images and in recordings become note text you can search, select and copy, on the Mac and the iPhone: images get on-device text recognition and Live Text; notes get on-device recording with a live transcript and playback with the spoken word highlighted.

**Architecture:** Each note's Loro document gets a `media` map keyed by file hash, holding either an image's recognised lines or a recording's transcript. It syncs and merges with the note, so a device that finds text already there never recomputes it. The core indexes that text in two new search columns and gives it to agents. WaymarkKit owns the recognition queue, the recorder and the transcriber (Vision, VisionKit, AVFoundation, Speech); the Mac and iPhone apps add Live Text, the image viewer, and the recording and playback panels.

**Tech Stack:** Rust (`crates/core`, no new dependencies), UniFFI (`crates/ffi`), Swift (WaymarkKit; Mac app AppKit/SwiftUI; iPhone app UIKit/SwiftUI), Vision, VisionKit, AVFoundation, Speech.

**Spec:** `docs/superpowers/specs/2026-12-22-personal-locked-audio-images-design.md` §3 (audio recordings) and §4 (text in images), with `docs/superpowers/specs/2026-12-22-shared-rules.md` (wins where they differ; §8 puts both on the iPhone). Personal and locked notes (§1, §2) are later plans.

## Global Constraints

- On-device only: no network call from Waymark for text recognition or speech. A language that can't be transcribed on the device is never sent to a server. Instead, the recording is saved without a transcript, with "Transcription in <language> isn't available on this device".
- Mac minimum macOS 15, iPhone minimum iOS 18. Use `SpeechAnalyzer`/`SpeechTranscriber` when `#available(macOS 26, iOS 26, *)`, otherwise `SFSpeechRecognizer` with `requiresOnDeviceRecognition = true`.
- Unsigned Mac app (hardened runtime off): no entitlements that need a developer account. Usage strings `NSMicrophoneUsageDescription` and `NSSpeechRecognitionUsageDescription` go in both apps' Info.plist. iPhone adds `UIBackgroundModes: audio`.
- Recording format: AAC in M4A, mono, 64 kbps. References: `![<title>](wm-audio://<64 hex>)` and `![<alt>](wm-img://<64 hex>)` (unchanged). Media store limits unchanged (images 20 MB, audio 200 MB).
- Machine-made text never moves a note to the top of the list: writing to `media` doesn't change `updated_at`. It isn't an agent edit either, and it doesn't set the agent mark.
- Only hashes still referenced in the body are indexed, shown to agents or kept on screen. Entries for removed references stay in the map (cheap, and Undo brings the image back with its text).
- Image text is recognised at Vision's accurate level with automatic language. Positions are stored normalised to 0–1 with a top-left origin.
- Shortcuts (shared rules): ⌥⌘R Record. Space plays/pauses when the playback panel has focus. Speeds 0.75×, 1×, 1.25×, 1.5×, 2×; skips ↺15 and 15↻ seconds.
- Copy (exact): "Recording… · Transcribing on this Mac · <language>" (iPhone: "on this iPhone"); search labels "Found in image" and "Found in recording"; agent sections `## Transcript: <title>` and `## Text in image: <alt text or file name>`.
- Tests never touch the user's real vault, Keychain, microphone or photos: temp `--data-dir`, `keychain: false`. Images are drawn at test time, and audio is synthesized or comes from an injected fake recorder or transcriber.
- iPhone tests run on the iPhone 16 Pro simulator (iOS 18.6) only. Run `apple/scripts/build-core.sh --ios` after any Mac build and before iPhone work.

## Review Focus

1. **Two devices recognise the same image or transcribe the same recording before syncing.** Both write the same `media` key. After the merge there is one value, the note body is untouched, and neither device recomputes it. Test in Task 1 (merge) and Task 4 (queue skips a present entry).
2. **A recording is cut short:** the app quits or crashes, the iPhone takes a call, or the microphone is unplugged. The audio recorded so far is kept. On the next launch a leftover file becomes "Recovered recording" in Inbox. Test in Task 7.
3. **An image or recording is deleted from the note.** Its text stops matching search and stops appearing in `read_note`. Putting the reference back (Undo) brings the text back without recomputing. Test in Task 2 and Task 3.
4. **The transcription language isn't available on the device,** or its model isn't downloaded. Nothing goes to the network, the audio is saved, and "Transcribe" on the card works later. Test in Task 7 with the fake transcriber.
5. **Typing in the note while the queue writes recognised text, or while a recording is going.** No keystroke is lost, the cursor doesn't jump, and the card lands where Record was pressed even after typing above it. Test in Task 4 (a concurrent edit) and Task 8 (card position).

---

### Task 1: `media` map in notes

**Files:**
- Modify: `crates/core/src/model.rs`, `crates/core/src/note.rs`, `crates/core/src/vault.rs`, `crates/core/src/lib.rs`
- Test: `crates/core/tests/vault.rs`, `crates/core/tests/sync.rs`

**Interfaces:**
- Produces:
  - `enum MediaText { Image { lines: Vec<TextLine> }, Transcript { language: String, text: String, words: Vec<Word> } }`, serde, `PartialEq`.
  - `struct TextLine { text: String, x: f32, y: f32, w: f32, h: f32 }`.
  - `struct Word { start_ms: u32, end_ms: u32, from: u32, to: u32 }`, where `from` and `to` are UTF-16 offsets into `text`.
  - `NoteDoc::set_media_text(&mut self, hash: &str, t: &MediaText)`, `media_text(&self, hash) -> Option<MediaText>`, `media_texts(&self) -> Vec<(String, MediaText)>`.
  - `Vault::set_media_text(&mut self, id, hash, &MediaText) -> Result<()>`. It saves and reindexes, and is a no-op when the value is already equal.
  - `Vault::media_text(&mut self, id, hash) -> Result<Option<MediaText>>`.
  - `Vault::missing_media_text(&mut self) -> Result<Vec<MissingMedia { note_id, hash, kind: MediaKind }>>`, over non-trashed notes, for references in the body with no entry.

- [ ] **Step 1: Write the failing tests:**
  - `media_text_round_trips` (set, then reload the vault from disk, then get);
  - `media_text_keeps_updated_at` (`updated_at` and list order unchanged);
  - `same_value_is_not_rewritten` (the note's version is unchanged);
  - `missing_lists_unrecognised_references` (one `wm-img` and one `wm-audio` without entries, plus one with an entry → 2 items);
  - in `sync.rs`, `two_devices_write_same_media_key` (merge → one value, body equal).
- [ ] **Step 2:** Run `cargo test -p waymark-core media_` and the sync test. Expected: FAIL (not defined).
- [ ] **Step 3: Implement.** Store each entry as a JSON string under `media/<hash>` (`ponytail:` one string per hash; split word timings out if a 2-hour transcript makes merges slow). Commit message `media`. `missing_media_text` loads each non-trashed note; leave a `ponytail:` comment about the full scan.
- [ ] **Step 4:** Run `cargo test -p waymark-core`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): recognised text and transcripts in the note`.

### Task 2: Search over image text and transcripts

**Files:**
- Modify: `crates/core/src/index.rs`, `crates/core/src/vault.rs`, `crates/core/src/model.rs`
- Test: `crates/core/tests/search.rs`

**Interfaces:**
- Consumes: Task 1 `media_texts`.
- Produces:
  - `notes_fts(id UNINDEXED, title, body, image_text, transcript)`;
  - `Index::upsert(meta, body, image_text: &str, transcript: &str)`;
  - `NoteSummary.found_in: Option<FoundIn>`, with `enum FoundIn { Image, Recording }`, set only when the query matched no title or body text;
  - `PRAGMA user_version = 2`. An older index is dropped and rebuilt on open.

- [ ] **Step 1: Write the failing tests:**
  - `finds_text_in_image` (hit with `found_in == Some(Image)`, and the snippet is from the image text);
  - `finds_words_in_transcript` (`Some(Recording)`);
  - `body_hit_has_no_found_in`;
  - `removed_reference_stops_matching` (edit the reference out → no hit; put it back → hit);
  - `old_index_is_rebuilt` (create a version-1 index file, open the vault → search finds image text).
- [ ] **Step 2:** Run `cargo test -p waymark-core --test search`. Expected: FAIL.
- [ ] **Step 3: Implement.** The column match uses FTS5 column filters (`{image_text} : …`). Only hashes referenced in the body are joined into the columns, each entry on its own line.
- [ ] **Step 4:** Run `cargo test -p waymark-core`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): search finds text in images and recordings`.

### Task 3: Agents, FFI and the Tauri label

**Files:**
- Modify: `crates/core/src/tools.rs`, `crates/ffi/src/lib.rs`, `apple/WaymarkKit/Sources/WaymarkKit/waymark_core_ffi.swift` (regenerated), `app/src/api.ts`, `app/src/components/Palette.tsx`, plus the Tauri note list if it shows snippets
- Test: `crates/core/tests/tools.rs`, `crates/ffi/tests/` (existing style), `app/src/components/*.test.tsx`

**Interfaces:**
- Consumes: Tasks 1–2.
- Produces:
  - `read_note` appends, in body order, `## Transcript: <alt>` + text or `## Text in image: <alt, or "image <first 8 hex>">` + lines.
  - FFI `Session.mediaText(noteId, hash) -> MediaTextRecord?`, `setMediaText(noteId, hash, MediaTextRecord)`, `missingMediaText() -> [MissingMedia]`.
  - `NoteSummary.foundIn: FoundIn?`.

- [ ] **Step 1: Write the failing tests:**
  - `read_note_appends_transcript_and_image_text` (exact headings, body order, removed references left out);
  - an FFI round-trip test;
  - a Tauri test that a summary with `foundIn: 'image'` shows "Found in image" under its title.
- [ ] **Step 2:** Run `cargo test --workspace` and `pnpm test -- Palette`. Expected: the new tests FAIL.
- [ ] **Step 3: Implement.** Regenerate the bindings with `apple/scripts/build-core.sh`.
- [ ] **Step 4:** Run `cargo test --workspace`, clippy, `swift test --package-path apple/WaymarkKit` and `pnpm test`. Expected: PASS, apart from the 13 known `App.test.tsx` errors.
- [ ] **Step 5: Commit** `feat: agents and the Tauri app see recognised text`.

### Task 4: Text recognition queue (WaymarkKit)

**Files:**
- Create: `apple/WaymarkKit/Sources/WaymarkKit/TextRecognizer.swift`, `MediaTextQueue.swift`
- Modify: `VaultStore.swift` (hook the queue to image add, `note_changed` from sync, and launch), `Paste.swift`
- Test: `apple/WaymarkKit/Tests/WaymarkKitTests/MediaTextTests.swift`

**Interfaces:**
- Consumes: Task 3 FFI.
- Produces:
  - `TextRecognizer.lines(in: CGImage) async throws -> [TextLine]`, top-left normalised.
  - `actor MediaTextQueue` with `enqueue(noteId:hash:kind:)`, `backfill()` (from `missingMediaText`) and `pause()`/`resume()`. It runs one item at a time at `.utility` priority, skips an entry already present, and survives relaunch, because `backfill` recomputes what's missing.
  - Audio items go to a `transcribe` closure, set by Task 7. Until then they are left for later.

- [ ] **Step 1: Write the failing tests:**
  - `recognisesDrawnText` (draw "Waymark 2026" into a CGImage → a line contains "Waymark");
  - `queueStoresTextOnce` (two enqueues of one hash → one recognise call);
  - `queueSkipsPresentEntry`;
  - `backfillFindsImportedImages`;
  - `editDuringRecognitionKeepsTyping` (apply an edit while the queue writes → both the body edit and the media entry are present).
- [ ] **Step 2:** Run `swift test --package-path apple/WaymarkKit --filter MediaText`. Expected: FAIL.
- [ ] **Step 3: Implement.** Use `VNRecognizeTextRequest` (accurate level, `automaticallyDetectsLanguage`) and convert Vision's bottom-left boxes to a top-left origin.
- [ ] **Step 4:** Run `swift test --package-path apple/WaymarkKit`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(kit): recognise text in images in the background`.

### Task 5: Mac Live Text and image viewer

**Files:**
- Create: `apple/Waymark/Editor/ImageOverlay.swift`, `apple/Waymark/ImageViewerPanel.swift`
- Modify: `apple/Waymark/Editor/StyledEditor.swift`, `MarkdownFragment.swift` (expose each image's frame, as `cardFrame` does for cards), `NoteDetailView.swift` (right panel), `NoteListView.swift` ("Found in image" / "Found in recording" under the title)
- Test: `apple/WaymarkKit/Tests/WaymarkKitTests/` for the viewer model; the Mac check is by hand, step 4

**Interfaces:**
- Consumes: Task 4 queue and `mediaText`.
- Produces:
  - `ImageAnalysisOverlayView` placed over each image frame, moving with scrolling and editing.
  - Menu items Copy, Look Up, Translate (system), plus Search Waymark, Copy All Text in Image and Open Image.
  - Space opens Quick Look.
  - The right panel (SwiftUI `.inspector`) has two modes, `.image(hash)` and `.recording(hash)`, one at a time. Image mode shows a zoomable image and "Text in this image" line by line; hovering a line outlines it on the image. Buttons: Copy Text, Insert into Note, Open in Preview.

- [ ] **Step 1: Write the failing tests:**
  - `viewerLinesComeFromMediaText` (model test: lines in order, "Copy Text" joins with newlines);
  - `insertIntoNoteAddsTextAfterImage`.
- [ ] **Step 2:** Run `swift test`. Expected: FAIL.
- [ ] **Step 3: Implement.** The overlay view is a real subview at the fragment's image frame. It is removed when the reference goes, and never writes into the text.
- [ ] **Step 4: Check by hand with a made-up vault.** Run the Mac app with `--data-dir` set to a temp vault holding a note with a drawn-text image.
  - Drag to select a word and Copy.
  - Open the viewer and hover a line.
  - Search a word from the image: the row shows "Found in image".
  - Take one screenshot per step into the scratchpad.
  Warn the user first, because the window takes focus. Then build the Mac app: Expected: `** BUILD SUCCEEDED **`.
- [ ] **Step 5: Commit** `feat(mac): Live Text and image viewer`.

### Task 6: iPhone Live Text and image viewer

**Files:**
- Create: `apple/WaymarkPhone/Editor/PhoneImageOverlay.swift`, `apple/WaymarkPhone/ImageViewer.swift`
- Modify: `PhoneEditor.swift`, `PhoneFragment.swift` (image frames), `NoteRow.swift` (found-in label), `WaymarkPhoneApp.swift` (start the queue)
- Test: `apple/WaymarkPhoneUITests/ImageTextTests.swift`

**Interfaces:**
- Consumes: Task 4 and Task 5's viewer model.
- Produces:
  - `ImageAnalysisInteraction` on a view placed at each image frame.
  - A long press offers Copy All Text and Open Image.
  - Tapping an image opens a full-screen viewer: a zoomable image, a "Text in this image" list, and Copy Text. Its touch targets are at least 44 pt.

- [ ] **Step 1: Write the failing UI tests:**
  - `tapImageOpensViewerWithText` (a DEBUG launch argument seeds a temp vault with an image and its stored text → the viewer lists the line);
  - `searchShowsFoundInImage`.
- [ ] **Step 2:** Run `xcodebuild test -project apple/Waymark.xcodeproj -scheme WaymarkPhone -destination 'platform=iOS Simulator,name=iPhone 16 Pro,OS=18.6' -only-testing:WaymarkPhoneUITests/ImageTextTests`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run the full WaymarkPhone scheme. Expected: all tests pass.
- [ ] **Step 5: Commit** `feat(phone): Live Text and image viewer`.

### Task 7: Recorder and transcriber (WaymarkKit)

**Files:**
- Create: `apple/WaymarkKit/Sources/WaymarkKit/Recorder.swift`, `Transcriber.swift`, `RecordingSettings.swift`
- Modify: `MediaTextQueue.swift` (audio items), `VaultStore.swift` (recovery on launch), `AudioPlayer.swift` (current-time publisher for highlighting)
- Test: `apple/WaymarkKit/Tests/WaymarkKitTests/RecordingTests.swift`

**Interfaces:**
- Consumes: Task 1 `MediaText.transcript`, Task 4 queue, and FFI `addMedia`.
- Produces:
  - `protocol Transcriber` with `live(language:) -> LiveTranscription` (fed `AVAudioPCMBuffer`s; publishes partial text; `finish() async -> MediaText?`) and `file(URL, language:) async throws -> MediaText`.
  - Implementations `AnalyzerTranscriber` (26+) and `LegacyTranscriber`, plus `FakeTranscriber` for tests.
  - `Transcribers.available(language:) -> Availability { ready, needsDownload, unsupported }`.
  - `final class Recorder: ObservableObject` with `start(noteId:language:)`, `stop() async -> RecordingResult { hash, transcript?, title }`, and `level: Float`, `elapsed: TimeInterval`, `partial: String`.
  - It writes to `<data-dir>/recordings-in-progress/<uuid>.m4a`, then adds the file to the media store and deletes it on stop.
  - `VaultStore.recoverRecordings()` turns each leftover file into a new Inbox note, "Recovered recording <date>", containing its card.
  - `RecordingSettings.language` (UserDefaults, per device, defaults to the system language).
  - Audio items in the queue transcribe only when speech permission is already granted. Otherwise they wait; the queue never asks for permission.
  - The recording title is "Recording <date time>".

- [ ] **Step 1: Write the failing tests:**
  - `stopAddsAudioAndTranscript` (fake input source and `FakeTranscriber` → the hash is in the media store, the transcript is stored);
  - `unsupportedLanguageSavesAudioOnly`;
  - `leftoverFileIsRecovered` (put a file in `recordings-in-progress`, open → an Inbox note with a card, the file is gone);
  - `queueTranscribesDroppedAudioWhenAllowed` and `queueWaitsWithoutPermission`;
  - `realSpeechReturnsText` (synthesize "hello world" with `AVSpeechSynthesizer.write` → `LegacyTranscriber.file` returns non-empty text; skipped when on-device recognition is unavailable).
- [ ] **Step 2:** Run `swift test --package-path apple/WaymarkKit --filter Recording`. Expected: FAIL.
- [ ] **Step 3: Implement.** `AVAudioEngine` input tap → `AVAudioFile` (AAC, 1 channel, 64 kbps) plus the live transcriber. Word timings come from `SFTranscriptionSegment` timestamps (legacy) or `audioTimeRange` runs (analyser).
- [ ] **Step 4:** Run `swift test --package-path apple/WaymarkKit`. Expected: PASS, with the real-speech test passing or skipped.
- [ ] **Step 5: Commit** `feat(kit): on-device recording and transcription`.

### Task 8: Mac recording and playback panels

**Files:**
- Create: `apple/Waymark/RecordingPanel.swift`, `apple/Waymark/PlaybackPanel.swift`, `apple/Waymark/Settings/RecordingPane.swift`
- Modify: `Commands.swift` (Note › Record ⌥⌘R), `NoteDetailView.swift` (toolbar Record button, panel modes), `StyledEditor.swift` (insert the card at the Record position), `WaymarkKit/AudioPlayer.swift` (`AudioCardView`: first transcript line, Transcribe button, tap opens playback), `WaymarkApp.swift` (ask before quitting while recording), `Info.plist`
- Test: `apple/WaymarkKit/Tests/WaymarkKitTests/` for the model parts; by hand, step 4

**Interfaces:**
- Consumes: Task 7 `Recorder` and `Transcriber`, and Task 5's right panel.
- Produces:
  - **Recording panel:** "Recording… · Transcribing on this Mac · <language>", a language menu, the live transcript, a level meter, a timer and Stop. If the model needs downloading, it offers Download (the system does it) or Record without transcript.
  - **Recording carries on** when you switch notes, and the panel stays on it.
  - **On Stop,** the card is inserted where Record was pressed, moved along by edits typed above it in that note. If the note changed some other way, the card goes on a new line at the end.
  - **Playback panel:**
    - the transcript with past lines grey and the current word highlighted;
    - clicking a word seeks there;
    - ↺15, play/pause and 15↻, with speeds 0.75×–2×;
    - Copy Transcript and Insert into Note;
    - Space plays and pauses when the panel has focus.
  - **Settings › Recording:** transcription language.

- [ ] **Step 1: Write the failing tests:**
  - `cardLandsWhereRecordWasPressed` (offset tracker: typing above moves it, typing below doesn't, a sync change means end of note);
  - `currentWordAtTime` (word timings → index at 0, mid-word and after the end);
  - `seekToWordSetsTime`.
- [ ] **Step 2:** Run `swift test`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Check by hand with a made-up vault,** warning the user first. Run with `--data-dir` set to a temp vault and launch argument `-fakeRecorder` (DEBUG only, compiled out of Release, plays a synthesized file in place of the microphone).
  - Record, type above the cursor, then Stop: the card is where Record was pressed.
  - Play: the words are highlighted. Click a word, change the speed, press Space.
  - Take a screenshot of each step.
  Then build the Mac app: Expected: `** BUILD SUCCEEDED **`.
- [ ] **Step 5: Commit** `feat(mac): record with live transcript and play with highlighting`.

### Task 9: iPhone recording and playback

**Files:**
- Create: `apple/WaymarkPhone/RecordingSheet.swift`, `apple/WaymarkPhone/PlaybackSheet.swift`
- Modify: `Editor/FormattingBar.swift` (Record button), `PhoneEditor.swift` (card insertion, card tap → playback), `Settings/SettingsView.swift` (Recording language), `Info.plist` (usage strings, `UIBackgroundModes` audio), `WaymarkPhoneApp.swift` (recovery on launch)
- Test: `apple/WaymarkPhoneUITests/RecordingTests.swift` (extend)

**Interfaces:**
- Consumes: Task 7 and Task 8's offset tracker and current-word logic (both in WaymarkKit).
- Produces:
  - **Recording sheet:** status line "… on this iPhone", the live transcript, a level meter, a timer and Stop.
  - **Recording keeps going** when the screen locks or the app goes to the background (background audio).
  - **Live transcript in the background:** if it stops there, the file is transcribed after Stop.
  - **Interruptions:** a call or Siri stops and saves what was recorded.
  - **Playback sheet:** the same controls as the Mac panel. Touch targets are at least 44 pt.

- [ ] **Step 1: Write the failing UI tests:**
  - `recordStopInsertsCard` (DEBUG `-fakeRecorder` → a card in the note with its first transcript line);
  - `playbackHighlightsWord`;
  - `interruptionKeepsAudio` (DEBUG hook posts an `AVAudioSession` interruption → the card is saved).
- [ ] **Step 2:** Run the `RecordingTests` UI tests on iPhone 16 Pro, iOS 18.6. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run the full WaymarkPhone scheme. Expected: all tests pass.
- [ ] **Step 5: Commit** `feat(phone): record with live transcript and play with highlighting`.

### Task 10: Docs and full suite

**Files:**
- Modify: `README.md` (sections "Text in images" and "Recordings"), and the spec's "Calls made while building" (from the ledger's `Ruling:` lines)

- [ ] **Step 1:** Write the README sections.
  - **Image text:** where it comes from and that it's searched; Live Text and the viewer.
  - **Recording:** permissions and language; that it's on-device only; what happens when a language is unavailable; recovery after a crash; background recording on the iPhone.
  - **Known limits:**
    - the unsigned Mac app may ask for permission again after updates;
    - the Tauri app only searches this text.
- [ ] **Step 2: Run every suite:**
  - `cargo test --workspace` and clippy with `-D warnings`;
  - `swift test --package-path apple/WaymarkKit`;
  - the Mac build, then `apple/scripts/build-core.sh --ios`, then the WaymarkPhone scheme on iPhone 16 Pro (iOS 18.6);
  - `cd app && pnpm test`.

  Expected: all pass, apart from the 13 known `App.test.tsx` errors.
- [ ] **Step 3: Commit** `docs: text in images and recordings`.
