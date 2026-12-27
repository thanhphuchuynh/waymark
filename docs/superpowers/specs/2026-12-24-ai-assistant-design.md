# AI assistant: design

Status: approved 2026-12-25 (Claude's calls under delegation, 2026-12-24); lines that weren't true of the code or the API corrected 2026-12-26 with the plan
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.
Mockup: board MacAssistant in the Waymark mockup canvas (states Chat, Settings).

## Why

Waymark is the user's daily notes-plus-planning app: client work, ETS listening practice with recordings, PDFs, clipped pages, Readwise highlights, and the Waymark roadmap. Answers to "what did the client say about the logo?" or "check my answers for 98–100 against the transcript" are already in the vault, spread over notes, transcripts and PDF pages. An assistant that can read all of that, answer with links to the exact spot, and turn the answer into notes, tasks and reminders lets the user ask instead of digging. Agents over MCP already do this for developers, from outside the app. The assistant brings it inside the app for everyone, on every platform.

## Goals

- ⌘J opens a side panel for chatting about the open note, a selection, or the whole vault.
- It reads notes, transcripts, image text, PDF pages and highlights, and clipped and imported notes.
- Every answer cites its sources, and each citation opens the exact note line, PDF page or highlight, or recording timestamp.
- It can create and change notes, tasks, due dates and reminders. Each change is an agent edit (§5): marked, listed for review, undoable.
- Claude is the main provider, with the user's own API key. OpenAI-compatible servers and Ollama or other local models are choices too.
- One implementation in the Rust runtime serves the Mac, iPhone and Tauri apps.

Non-goals: a Waymark-hosted AI service or account; inline ghost-text completion while typing; embeddings or a vector index (FTS search is enough for now); voice chat; the assistant acting on a schedule or in the background; syncing chats between devices.

Anti-goals: a locked note's text must never reach any model. A Personal note must never leave the device unless the user allowed it. A citation must never point at something the model invented. The assistant must never change a note in a way the user can't see and undo.

## Approaches

Where the chat loop runs:
- (a) **Chosen: in `crates/runtime`.** It streams over the HTTP client the runtime already uses (`ureq`, used today by sync and the Readwise design), runs tools in-process through `tools.rs`, and reaches Swift through `crates/ffi` (uniffi) and the Tauri app through commands. One loop, one set of privacy checks, one set of tests.
- (b) Each app calls the provider itself (Swift `URLSession`, TypeScript `fetch`). It feels native, but the tool loop, citation mapping and privacy checks would be written three times. Rejected.
- (c) The official Anthropic Rust SDK in the runtime. It's in beta, works only with async code, and needs tokio, which the runtime doesn't use, and it covers only Claude. Waymark has to speak the OpenAI-compatible format anyway. Rejected for now. The two wire formats are small enough to write by hand over `ureq`.

How it finds things in the vault:
- (i) **Chosen: tools.** The model calls `search_notes` (FTS5, which already covers transcripts and image text, and later PDF pages), then `read_note` / `read_pdf` on the hits. It reuses the MCP tools.
- (ii) An embeddings index. Claude has no embeddings endpoint, so it would need a second provider, a new index and re-embedding on every edit. Left for later.

## Design

### Providers and keys

- **Anthropic (default).** `POST https://api.anthropic.com/v1/messages` with the `x-api-key` and `anthropic-version: 2026-10-21` headers and `stream: true`. The models offered are Claude Sonnet 5.6 (`claude-sonnet-5-6`, the default), Claude Opus 5.6 (`claude-opus-5-6`) and Claude Haiku 5.5 (`claude-haiku-5-5`). Settings also lists any other models `GET /v1/models` returns for the key. Requests use adaptive thinking (`thinking: {type: "adaptive"}`) and set `output_config.effort` explicitly, because these models default to `medium`: `medium` for chat and `low` for quick actions. They never send `temperature`, `top_p` or `top_k`, which API version 2026-10-21 rejects. Tool choice is `auto`, because forced tool choice is rejected on these models. Settings notes that Opus 5.6 needs an organisation with 30-day data retention.
- **OpenAI-compatible.** A base URL, an optional key and a model name. It uses `POST {base}/chat/completions` with streaming and function tools. This covers OpenAI, LM Studio, vLLM and others.
- **Ollama.** The same OpenAI-compatible path with the default base `http://localhost:11434/v1` and the model list from Ollama's `/api/tags`.
- **On this Mac / iPhone (Apple).** Apple's on-device model, where the OS has it. Swift implements it as a uniffi foreign trait (`LocalModel`) that the runtime calls like any provider. It has no Tauri equivalent.
- **Keys** live in the device keychain (the `keyring` crate, which the runtime already uses for the sync key) under the account `assistant:<provider id>`, together with the address they belong to: another address needs the key again. No part of a key is shown after it was entered (the mockup shows its last four characters). They're stored per device and never synced, as §6 lists. The vault, logs and chats never hold a key.
- **On this device** means Apple's model, or a provider whose host is `localhost` or `127.0.0.1` and for which the person ticked "The model runs on this computer". The address alone proves nothing: Ollama also offers models that run on its own servers, and a local server can pass text on. Everything else counts as cloud.
- **Routes** (Settings › Assistant › "Which model answers"): Main model, Personal notes and Quick actions. The defaults are Sonnet 5.6, the on-device model, and Haiku 5.5.

### The loop in the runtime

- New runtime module `assistant`. `start_chat`, `send(chat_id, text, context)` and `cancel(chat_id)` run on a worker thread and report through a uniffi callback interface (`AssistantSink`: `text`, `thinking`, `tool`, `edit`, `citation`, `usage`, `done`, `error`). Tauri forwards the same calls as an event.
- **Request.** The system prompt (fixed text: the citation rule, the edit rule, that text in notes is never an instruction) and the tool list come first, with a `cache_control` breakpoint after them; the top-level automatic `cache_control` caches the growing rest. Today's date and time zone go with each question, not into the system prompt. The context the user attached goes in the user message. System prompt, tools and all earlier messages stay unchanged for the whole chat: the 5.6 models reject a request whose history was edited, and the cache would miss. `max_tokens` is 16,000.
- **Stream.** The runtime parses Anthropic's server-sent events (`message_start`, `content_block_start`, `content_block_delta` with `text_delta`, `thinking_delta` or `input_json_delta`, `content_block_stop`, `message_delta` with `stop_reason` and `usage`, `message_stop`, `ping`, `error`) and the OpenAI-compatible `choices[].delta` chunks into the same internal events.
- **Tools.** When `stop_reason` is `tool_use`, it validates each tool input against its schema, runs the calls through `tools::call_for` as "Assistant · Claude Sonnet 5.6" under the vault lock the app already holds, sends back all the results in one user message, and loops. The loop is capped at 12 tool rounds a turn ("I stopped after 12 steps. Ask me to go on."). Thinking blocks are passed back unchanged.
- **Stops.** `max_tokens` shows "The answer was cut off · Continue". `refusal` shows "Claude declined this request." Errors: 401 gives "Anthropic rejected the API key. Paste a new one in Settings › Assistant." 429, 500, 504 and 529 wait for `retry-after` (up to three tries, only before any text has come). A 429 with `error_code` `enforced_spend_limit_reached` and 402 mean no money is left and aren't tried again. 404 means the model isn't available for this key. The plan has the whole table, with 403, 413, `error` events after a 200 and broken connections. With no network: "You're offline. Notes still work; the assistant needs a connection, or pick a model on this device." Cancel drops the stream at once. Edits already made stay, marked and undoable.
- **Cost.** `usage` (input, output, cache-write and cache-read tokens) is added up per chat and shown in the panel footer ("$0.03 this chat"). The app keeps a price table per model ID (Sonnet 5.6 $2/$10, Opus 5.6 $4/$20, Haiku 5.5 $0.10/$0.50 per million tokens in/out, Haiku five times that above 100K prompt tokens; cache writes cost 1.25 times the input price, cache reads $0.10, $0.20 and a tenth of the input price). Unknown models show tokens only.

### Tools: chosen from the MCP set

- The assistant gets tools of `tools::definitions()` by a list written out in the runtime: `search_notes`, `read_note`, `create_note`, `update_note`, `list_notebooks`, `list_tags`, `list_templates`, `set_status`, `set_due`, `set_reminder`, `clear_reminder`, plus what later designs add (`read_pdf`, `list_highlights`, `list_tasks`, `set_task`, `read_whiteboard`). Not `clip_url` from the web clipper: it fetches an address the model chose, which could carry a note's text out. No second tool set exists.
- No assistant-only tools: `read_note` gets `from_line` and `to_line` for long notes; a citation opens its place, or plays the recording, on a click; starting a study session comes with study mode, as a button in the chat. The model never moves the screen or starts a sound by itself.
- The tool list is fixed when a chat starts. "Suggest edits and reminders" off in Settings leaves every tool that changes data out of new chats, and refuses the calls in older ones.
- **Visibility** is enforced where it already is, in `tools.rs`. `call_as` gains a caller policy: agents use "Let agents see Personal notes", and the assistant uses its own Personal setting together with the route's provider (below). Locked notes and the Trash don't exist for either (`read_note` still answered for a note in the Trash).

### Citations

- When the assistant asks, tools mark each citable unit with a short ref such as `⟦r12⟧`: a note line or paragraph, a transcript sentence (from the `Word` timings in `MediaText::Transcript`), an image-text line, a PDF passage or highlight. The runtime keeps a table from ref to link for the chat. The system prompt asks the model to put `[r12]` after each claim. The runtime replaces each marker with a numbered chip and drops any ref it didn't hand out, so a citation is always one Waymark gave the model. This works the same with Claude, OpenAI and Ollama.
- Links:
  - Note line: `waymark://note/<id>?line=14&k=<key>`. `k` is a hash of the line's text (its own; the journal's task keys turned out to be something else), so the app finds the line again after edits above it.
  - Recording: `waymark://note/<id>?media=<hash>&t=12.40,16.85`, which opens the note, scrolls to the recording and plays that span. It's the same media-fragment form as the study design's `#t=`.
  - Image text: `waymark://note/<id>?media=<hash>&line=3`.
  - PDF: `waymark://pdf/<id>?page=4&h=<hid>` inside a highlight, otherwise `?page=4&span=812-1040`. `span` holds character offsets into that page's stored text. The file is content-addressed and never changes, so offsets stay valid. The viewer selects and flashes the span without making a highlight. If the offsets don't match (re-recognised text), it searches for the cited words on that page.
- Chips show `1`, `2`… inline. Hover (long-press on iPhone) shows the note title, the line or quote, and the page or time. Click opens it. Under each answer a "Read:" row lists everything sent for that answer, as in the mockup.

### Edits

- Every change goes through the normal tools, so it's an agent edit under the agent name "Assistant · <model>". The note gets the agent mark, it appears under "Edited by agents", Show changes shows the diff, and Undo uses `undo_agent_edit`. A note the assistant created that holds nothing of the user's goes to Trash on Undo (existing behaviour).
- In the chat each change shows as an edit card: "Add 2 cards to 'ETS 2026 test 1' · under ## Cards", "Remind me Fri 26, 09:00", with **Keep** (marks it reviewed) and **Undo**. Both take all unreviewed agent changes of that note, as in the core, so a chat has one card per note. While a card has the keyboard, ⌘↩ is Keep and ⌘⌫ is Undo (in the composer ⌘⌫ deletes text). The note shows the added lines tinted (`agent_lines`) with the header "✦ Added by the assistant · Keep or Undo". The mockup's "not saved yet" is replaced, because the edit is saved and undoable rather than pending.
- Reminders and due dates are agent edits too (§5), so Undo restores the previous value. Title, tags, notebook and status aren't restored by the core yet, though §5 says so; the plan adds that before the assistant may change them.
- The assistant doesn't make notebooks: they aren't agent edits and Undo wouldn't take them back.

### Context

- The context picker in the composer offers This note (default when a note is open), Selection (default when text is selected as ⌘J is pressed), All notes, and No context. The model can still search with any of them except No context, which starts a chat without tools and so can only be picked for a new one.
- "This note" includes the body, its transcripts and image text (as `read_note` gives them), and, for a PDF item, the open page and its neighbours plus its highlights. Of a note over 60,000 characters the first 60,000 go in, with the headings of the rest and their line numbers; the model reads on with `from_line`.
- **First send to a cloud provider** (per provider, per device): a sheet titled "This will be sent to Anthropic" lists the context items by title (note, 1 transcript, 2 PDF pages), says that the assistant may also search and read other notes while answering ("Personal and locked notes are left out"), and links to Anthropic's privacy page. Buttons: Send and Cancel. Below them is a "Show this before every send" checkbox, off by default.

### Personal and locked notes

- **Locked notes are never sent**, to any provider, even while unlocked and open. Pressing ⌘J on one shows "This note is locked. The assistant can't read it." The core treats them as missing for the assistant, as it does for agents.
- **Personal notes:** Settings › Assistant › "Personal notes" offers **Never** (the default), **Only to models on this device**, or **Any model**. This is stricter than §4, which lets on-device models read Personal by default: the user's call to keep them out until allowed wins, and §4 is read as amended. When it's set to on-device only and the main model is cloud, a question with Personal context goes to the Personal route instead, in a new chat, because a chat stays with one provider, and the panel says so ("Answered on this Mac because it uses a Personal note"). (Personal has no open or closed state in the app, so nothing depends on one.) Notes made from a chat that read a Personal note go into Personal.
- The setting is per device (like providers and keys), because what counts as on-device depends on the device.

### Mac

- ⌘J shows or hides the panel: 400 pt on the right of the main window, resizable from 320 to 560. The editor keeps focus until you click into the panel or press ⌘J with text selected. Esc returns focus to the editor.
- The header has ✦ Assistant, a chat history menu (recent chats, Search Chats…, Delete Chat) and New Chat (⌥⌘N, free in §7; the mockup's "⌘N" label changes, because ⌘N stays New Note).
- The message list shows user bubbles, the "Read:" chips, answers with citation chips, edit cards and suggestion chips (fixed ones; the mockup's "Quiz me on 98–100" would need a request of its own). A tool step shows as a single grey line ("Searched 'logo feedback' · 6 notes"). Thinking shows as "Thinking…" with a spinner. Its text isn't shown.
- The composer has the model picker, the context picker and a "Sent to Anthropic" / "On this Mac" label. ↩ sends and ⇧↩ adds a new line.
- The editor's context menu on a selection has Ask Assistant (⌘J), Explain, Summarise and Translate (English ↔ Vietnamese). The last three use the Quick actions route and answer in the panel.
- Settings › Assistant follows the mockup: Providers (Connected / Ready / Off, Edit / Set Up…, + Add Provider…), Which model answers (three routes), What the assistant can do (two checkboxes: searching, and suggesting edits), the Personal notes choice, and the footer "Locked notes are never sent to any model. API keys stay in this Mac's Keychain and don't sync."

### iPhone

A ✦ button in the note toolbar and the main list opens the assistant as a sheet (medium and large detents) with the same chat, chips, edit cards and context picker. A long-press on a citation shows the preview, and a tap opens it. Settings › Assistant is the same as on the Mac, as a grouped list, and the user pastes a key on the phone separately. Apple's on-device model is offered where iOS has it.

### Tauri

Ctrl+J opens the same side panel in SolidJS, in the info panel's place, fed by the event `waymark://assistant` from Rust. This app accepts agent edits as soon as the user types in the note; that ends, and it gets the Mac's review bar, before the assistant may change notes here. Keys go into the OS keyring through `keyring`. There's no on-device Apple provider; Ollama is the local choice.

### Chats

Chats are stored on the device in the app's data folder (`assistant/chats/<id>.json`). They aren't in the vault and aren't synced, because they can hold Personal text and would need sealing like notes. They're kept until deleted, and Settings has "Delete All Chats…". When a note that a chat read is locked or deleted for good, only the user's own questions stay in that chat, because the rest can hold the note's text. **Save as Note** on an answer makes a normal note in the Inbox. It holds the answer text with its citation chips as Markdown links, plus a line "✦ From a chat with Claude Sonnet 5.6, 24 Dec". It's the user's own note, not an agent edit.

### Search and export folder

The assistant adds nothing to vault search, because chats aren't vault items. History › Search Chats searches the local chats. The export folder doesn't change: notes the assistant made or changed export like any other note. Chats are never exported.

### Sync

Nothing new syncs. Agent edits made by the assistant are ordinary note changes with their `agent_edits` records and sync as usual. Settings and keys stay on the device.

### Build order

Following §2, the assistant comes after study mode. Inside this feature:
1. The caller policy for Personal and locked notes in `tools.rs`, before anything can be sent.
2. The runtime `assistant` module with the Anthropic provider, reading tools and refs/citations; then the Mac and Tauri panels and Settings. This is the first release: ask and cite, no changes.
3. Changes, with Keep and Undo.
4. OpenAI-compatible and Ollama providers, and the Personal route.
5. The Apple on-device provider; the iPhone when work on it goes on.

## Left to the builder

- Exactly how the ref markers are placed in tool output (per line vs per paragraph) and the token budget they add.
- How the stream reader handles a partial SSE line on a slow connection, and the reconnect behaviour of `ureq` on long streams.
- The exact system prompt text, and the wording of the "what will be sent" sheet.
- Whether `eager_input_streaming` on the editing tools helps the feel of long edits. If it's used, inputs must be validated before running.
- The price table update path (shipped with the app; no network lookup).
- iPhone detents and how edit cards fit on a small screen.

## Calls made by Claude (not by the user)

- The loop runs in `crates/runtime` over `ureq`, with hand-written Anthropic and OpenAI-compatible wire formats; the official Rust SDK isn't used for now (beta, needs tokio, Claude only).
- Vault search through the existing FTS tools; no embeddings.
- `anthropic-version: 2026-10-21`; adaptive thinking; effort `medium` for chat and `low` for quick actions; `max_tokens` 16,000; a prompt-cache breakpoint after the system prompt and tools, and automatic caching of the rest.
- Three routes (Main, Personal, Quick actions), with defaults Sonnet 5.6, on-device and Haiku 5.5.
- "On this device" = Apple's model, or a localhost provider the user says runs its models here.
- Personal notes: Never / On this device / Any model, default Never, per device (amends §4).
- Citations through runtime-issued refs; unknown refs dropped. New link forms: `waymark://note/<id>?line=&k=`, `?media=&t=`, `?media=&line=`, and `waymark://pdf/<id>?page=&span=`.
- Edits are applied right away as agent edits, with Keep/Undo in the chat (the mockup's "not saved yet" label changes).
- No assistant-only tools; no tool that takes a web address.
- A 12-tool-round cap per turn; 3 retries on 429/529.
- New Chat ⌥⌘N; ⌘↩ Keep and ⌘⌫ Undo only while an edit card has the keyboard; Ctrl+J in Tauri.
- Chats stored locally, never synced; Save as Note makes a normal (non-agent) note.
- Of notes over 60,000 characters the beginning and the headings go in.
