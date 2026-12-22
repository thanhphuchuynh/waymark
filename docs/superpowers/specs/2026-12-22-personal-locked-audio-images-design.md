# Personal space, locked notes, audio recordings and text in images: design

Status: draft, awaiting approval
Mockups: Waymark mockup artifact, row "Personal space, locked notes, audio and images" (boards MacLocked, MacAudio, MacImages).

## Why

Waymark is a developer notes app, but the user also wants to use it for everyday notes, the way Apple Notes is used: private notes kept away from work and agents, notes behind Touch ID, voice recordings with a transcript (practising English listening tests is the first use), and photos of pages whose text can be searched and copied.

Four features, designed together because they share one idea: text that Waymark makes for you (a transcript, the words in a photo) behaves like note text, and anything private stays out of search, agents and export.

## Goals

1. **Personal space.** A Personal section in the sidebar with its own notebooks. Agents never see Personal notes.
2. **Locked notes.** Any note can be locked. A locked note's text, recordings, transcripts and images are encrypted on disk and need Touch ID or the lock password to open.
3. **Audio recordings with transcripts.** Record into a note; the transcript appears while recording, on the device, offline. Play back with the spoken word highlighted. Transcripts are searchable.
4. **Text in images.** Words in images are recognised on the device when the image is added. Search finds them, and you can select, copy and look up text in the image, or open it in a viewer with its text beside it.

## Non-goals

- Editing a transcript in place (v1: Insert into Note copies it as normal text you can edit).
- Recording and transcribing in the Tauri app (Windows/Linux). It plays recordings and shows synced transcripts and image text.
- Document scanning, drawing and markup on images.
- Transcribing phone calls or system audio. Microphone only, plus audio files you drop in.
- Hiding locked notes' titles (titles stay visible, as in Apple Notes).
- Protecting against malware running as the user while notes are unlocked.

## Anti-goals

- Anything sent to a server for transcription or text recognition.
- A locked note's text ever written to disk, the index, Spotlight, export or an agent unencrypted.
- A forgotten lock password silently losing notes.

## Approaches

**Locked notes: what "locked" means.**
- (a) A Touch ID screen in front of a normal note. Cheap, but the text stays readable on disk, in search and by agents. Rejected: it doesn't match what Apple Notes promises.
- (b) **Chosen:** the note is encrypted with a lock key; Touch ID or the lock password releases the key. Costs real work in storage, sync and search, but it's what the user expects.

**Lock password.** The user picked a separate lock password over reusing the sync account password, because it also works for people who never sync.

**Where recognised text lives.**
- (a) Recognised again on every device. Wasteful, and Windows/Linux can't do it.
- (b) A separate sidecar blob per image or recording. Another kind of file to sync, store and garbage-collect.
- (c) **Chosen:** inside the note itself (the note's Loro document gets a `media` map). It syncs, merges and goes into version history with no new file kind, and when the note is locked it's encrypted with everything else.

**Transcription engine.** Apple's on-device speech recognition on the Mac and iPhone (chosen). Whisper-class models are an option later for Windows/Linux, out of scope here.

## Design

### 1. Personal space

- **Model.** `Notebook` gains `personal: bool` (top-level notebooks only; children inherit). A note is Personal when its notebook is. Inbox stays a work space.
- **Sidebar.** A Personal section between Library and Notebooks, with its own notebooks and a quiet line "Agents can't see Personal". New Notebook in that section makes a Personal notebook. Dragging a note or notebook in or out of Personal moves it.
- **Agents.** Every agent tool (`waymark-mcp` and the app's agent endpoint, both through `crates/core/src/tools.rs`) treats Personal notes as not existing: list and search skip them, read/edit/delete answer "not found", create cannot target a Personal notebook. Enforced in the core, not in each app.
- **Export folder.** Personal notes are skipped by the one-way Markdown export.
- **Spotlight.** Unlocked Personal notes stay in Spotlight; it's the user's own Mac. Locked notes never are (below).
- **Setting.** Settings › Agents › "Let agents see Personal notes", off by default. Locked notes stay hidden even when it's on.

### 2. Locked notes

**Keys.**
- One random 32-byte **lock key** per vault encrypts all locked notes.
- It is wrapped by the **lock password** (Argon2id with the vault's KDF defaults, the same code as `crypto.rs`) and by a **recovery key**. A syncing vault reuses its existing recovery key; a local-only vault shows a new recovery key once when the lock password is set ("Save this; it's the only way back if you forget the lock password").
- The wrapped key and an optional password hint live in the workspace document (`lock` entry), so they sync to every device. Changing the password rewraps the key; locked notes aren't re-encrypted.

**Touch ID.**
- With "Use Touch ID" on, the lock key is also stored in the login Keychain for this Mac. Opening a locked note runs `LAContext` with `.deviceOwnerAuthenticationWithBiometrics`; on success the app reads the key. "Use Lock Password…" falls back to the password.
- Known limit, my call: the unsigned app can't use a Keychain item bound to biometrics (that needs the data-protection keychain and a signed app). The key is protected by the login Keychain's per-app access, and Touch ID is a gate in the app. When the app is signed later, move the key to a `.biometryCurrentSet` item.
- iPhone: Face ID the same way, after the iOS app exists.

**Unlocked session.** Unlocking opens all locked notes on that device. They lock again together after 5 minutes without using a locked note, when the Mac sleeps or the screen locks, when the app quits, or with Lock Now (⌃⌘L, also a toolbar button). The key is held only in memory and zeroed when locking.

**What locking does.**
- `NoteMeta` gains `locked: bool`. The title stays plain.
- On disk the note file is the Loro snapshot sealed with the lock key (`notes/<id>.locked`, XChaCha20-Poly1305 via the existing `seal/open`). Version history, transcripts and image text are inside the snapshot, so they're encrypted too.
- The index keeps the title only: no body in FTS, snippet "Locked", no backlinks out of it, no `[[` suggestions from its text. Links to it still show its title.
- Images and recordings used by a locked note are stored on disk sealed with the lock key (`media/<hash>.<ext>.locked`); a plain copy is deleted when no unlocked note uses it.
- Spotlight item removed; export skipped; agents treat it as not existing (even with the Personal setting on); Shortcuts actions and future widgets never return its text.
- Locking a note while it's open replaces the editor with "This note is locked" right away.
- Remove Lock (password or Touch ID) turns it back into a normal note.

**Sync.**
- A locked note's changes go into the device's change file with an inner seal: the entry is `seal(lock_key, update)` and marked locked. Its media blobs are uploaded with a one-byte "lock-sealed" header inside the usual vault seal.
- A device that receives locked entries while locked stores them sealed in `pending/<id>/` and merges them into the note the next time it's unlocked. Nothing locked is ever written plain.
- Edits made on another device before it learned about the lock are merged normally; that device seals from its next save.
- Known limit: change files written before a note was locked stay readable with the vault key until they're pruned after the next snapshot. The doc and the lock sheet don't claim otherwise.

**First lock.** The "Set lock password" sheet from the mockup: password, verify, hint, Use Touch ID, and the warning that Waymark can't open locked notes without the password or recovery key.

### 3. Audio recordings with transcripts

**In the note.** A recording is one Markdown line: `![Questions 98–100](wm-audio://<hash>)`. The editor shows it as a card (title, date, length, Play, the first transcript line, a progress bar while playing). The Markdown file stays plain text.

**Files.**
- The media store (today's `images.rs`) accepts audio: M4A/AAC, MP3, WAV, sniffed by magic bytes. Images keep their 20 MB limit; audio files up to 200 MB (about 7 hours at the recording format below). The sync server's 512 MB file limit covers it.
- Recordings are AAC in M4A, mono, 64 kbps, about 29 MB an hour.
- Garbage collection already removes unused files after 30 days; it applies to audio too.

**Transcripts.** Stored in the note's `media` map, keyed by file hash: language, full text, and word timings (start, end, per word) for highlighting. About 200 KB for an hour of speech. Transcripts sync and merge with the note and are encrypted when it's locked.

**Recording (Mac).**
- Record (⌥⌘R, toolbar button, Note menu) inserts a card at the cursor and opens the right panel: "Recording… · Transcribing on this Mac · <language>", live transcript, level meter, timer, Stop.
- Speech: `SpeechAnalyzer`/`SpeechTranscriber` on macOS 26 and later; on macOS 15, `SFSpeechRecognizer` with `requiresOnDeviceRecognition`. If the language model isn't downloaded, the panel offers to download it from Apple (the system does it) or record without a transcript and transcribe later.
- Language: Settings › Recording › Transcription language (defaults to the system language), and a menu in the panel.
- Permissions: microphone and speech recognition prompts on first use. Known limit of the unsigned build: macOS may ask again after updates.
- Recording continues when you switch notes; the panel stays on the recording. Quitting asks first.
- Dropping or importing an audio file adds a card and transcribes it in the background.

**Playing.** The right panel (mockup "Playing"): transcript with past lines grey and the current word highlighted, ↺15 / play-pause / 15↻, speed (0.75×, 1×, 1.25×, 1.5×, 2×), Copy Transcript, Insert into Note. Clicking a word seeks there. Space plays/pauses when the panel has focus.

**Search and agents.** Transcript text goes into a new FTS column (`media`); a hit shows "Found in recording". Agents' `read_note` appends transcripts after the body under `## Transcript: <title>`; `search_notes` searches them. Personal and locked rules apply.

**Tauri app.** Shows the card, plays the file in its preview with the transcript highlighted (word timings are in the note), and searches transcripts. No recording.

### 4. Text in images

**Recognising.** When an image is added (paste, drop, import, sync from a device that hasn't recognised it), the Mac runs Vision's text recognition (accurate level, automatic language) in the background and stores the result in the note's `media` map: lines of text with their positions. If another device already stored it, nothing is recomputed.

**Selecting.** In the editor, images get VisionKit's Live Text overlay (`ImageAnalysisOverlayView`): drag to select text, right-click for Copy, Look Up, Translate, plus Waymark's Search Waymark, Copy All Text in Image, and Open Image. Space opens Quick Look.

**Viewer.** Clicking an image opens the right panel (mockup "Viewer"): zoomable image, "Text in this image" line by line (hovering a line highlights it in the image), Copy Text, Insert into Note, Open in Preview. Same panel position as the recording panel; only one is open at a time.

**Search and agents.** Image text goes into the same `media` FTS column; a hit shows "Found in image", and the matched words are highlighted on the image. Agents' `read_note` appends `## Text in image: <alt text or file name>`. Personal and locked rules apply.

**Tauri app.** Searches image text and shows it in the image viewer; no recognising.

## Build order (for the plans later)

1. Core: `media` map in notes, audio in the media store, `media` FTS column, agent tools include transcripts and image text.
2. Mac: text in images (Vision + VisionKit + viewer). Smallest, proves the `media` map.
3. Mac: audio recording, transcription and playback panel.
4. Core + Mac: Personal space.
5. Core + Mac: locked notes (keys, sealed storage, sync inner seal, pending queue, Touch ID).
6. Tauri: playback, transcripts, image text, Personal and locked UI (password only).

## Constraints

- On-device only for speech and text recognition; no network calls from Waymark for either.
- Mac app minimum stays macOS 15; newer speech APIs used when available.
- Unsigned (ad-hoc) Mac app: no entitlements that need a developer account.
- Existing crypto (`crypto.rs`: Argon2id defaults, `seal/open`) is reused; no new crypto primitives.
- Tests never touch the user's real vault or Keychain (temp `--data-dir`, `keychain: false`).

## Left to the builder

- Exact FTS ranking between body, transcript and image text hits.
- The card and panel's exact layout within the mockups.
- How word timings are compressed in the `media` map.
- How long the recognition queue waits before running on a busy Mac.
