# Web clipper: design

Status: draft (Claude's calls under delegation, 2026-12-24; awaiting the user's review)
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.

## Why

Heptabase lets you save a web page into your notes, and the user wants the same in Waymark: an article they're reading for an ETS practice set, a library's docs page for client work, or a blog post about CRDTs for Waymark itself. Today they copy and paste, which loses the images and the link back to the page. A clip should become a normal Markdown note that remembers where it came from.

Much of what they learn from is spoken, not written: TOEIC listening walkthroughs on YouTube, English podcasts for listening practice, conference talks about sync. Those should become notes too, with a transcript they can search and quote down to the second.

## Goals / Non-goals / Anti-goals

Goals:
- Save a page as a readable note: title, article text as Markdown, images stored in the media store, a link back to the source.
- Three ways in: Clip from URL inside the app (all platforms, iPhone included), a browser extension for Chrome, Edge and Firefox, and agents (`clip_url`).
- Clip the whole article, only the selection, or a bookmark.
- Warn before clipping the same page twice.
- YouTube videos as notes: a video card and a timestamped transcript from the video's captions, fetched without an API key.
- Podcast episodes as notes: the audio imported into the media store and transcribed on the device, from a dropped file, an episode URL, or a pick from a feed's episode list.
- Transcripts of videos and podcasts are searchable ("Found in video", "Found in podcast"), and every timestamp is a link that can be cited.

Non-goals (for now):
- An iPhone Share extension. It needs an App Group, and an App Group needs signing. Until the app is signed, the iPhone uses Clip from URL with the URL on the clipboard.
- Safari. It comes later through Xcode's web extension converter, once the app is signed.
- Highlights or annotations on the live page, re-fetching a page to update a clip, and saving full-page snapshots (PDF, MHTML).
- An offline queue in the extension. If the app isn't running, the extension says so.
- Podcast subscriptions: no followed feeds, no checking for new episodes, no auto-download. A feed URL is only a list to pick from, once.
- An in-app video player, downloading YouTube video or audio, YouTube playlists and channels (a playlist link clips only the video in `v=`).
- Transcribing anything in the Tauri app (as for recordings).

Anti-goals:
- No Waymark server and no third-party service ever sees the URL or the page. Every fetch and every extraction runs on the user's device.
- No remote content left in a note: a clip never loads images or scripts from the web when it's opened. This is also why there's no embedded YouTube player.
- No YouTube API key, Google account or caption service in between: captions come straight from youtube.com to the device.
- The browser-facing port must never become a way into the vault. It can create clips and list notebooks, nothing else.

## Approaches

- (a) **Chosen: extract on the device, in two places.** The core extracts articles in Rust for Clip from URL and agents. The extension runs Mozilla's Readability.js and Turndown inside the page, so it sees exactly what the user sees, including pages behind a login and pages built by JavaScript. Both paths produce the same thing: Markdown plus images.
- (b) Extension only. Gives the best extraction, but there's nothing on the iPhone and nothing for agents. Rejected.
- (c) Have the extension send only the URL and let the app fetch it. One extractor, but logged-in and JavaScript-built pages come back empty or as a login wall. Rejected. The extension sends the content itself.

## Design

### What a clip is

A clip is a normal note, not a new kind of object.
- **Title:** the page title as Readability gives it (the " | Site name" suffix dropped), editable in the popup.
- **Body:** the article as Markdown: headings, lists, links, code, quotes and tables (Turndown with the GFM plugin in the extension, the same rules in the core). Scripts, forms, iframes, ads and comments are removed. The source isn't repeated in the body.
- **Meta (new keys in the Loro `meta` map, synced, added to shared rules §3):** `source_url` (after redirects), `clipped_at` (ms) and `site` (`og:site_name`, else the host without `www.`). `source` stays the importers' field, so a clip isn't recorded as imported.
- **Notebook and tags:** chosen in the dialog or popup. The default is Inbox; the last notebook used is remembered per device.
- **Images:** each `<img>` (largest `srcset` candidate up to 2000 px) is downloaded, goes through the media store's `add_image` checks (PNG/JPEG/GIF/WebP, 20 MB, sniffed, no SVG) and becomes `![alt](wm-img://<hash>)`. At most 40 per clip. A failed or extra image becomes a plain link, `[Image: alt](https://…)`, so opening a clip never loads anything from the web.
- **Source chip:** under the title: site, domain, "Clipped 24 Dec". Click opens `source_url` in the default browser; the context menu has Copy Link. It's drawn from meta, like the due-date chips.
- **Modes:** *Article* (default); *Selection* (extension only): the selected part, converted the same way; *Bookmark*: the page description as a quote, nothing else.
- **Thin pages:** under 200 characters extracted, Clip from URL says "Couldn't find an article on this page" and offers Save as Bookmark. Paywalls and JavaScript-built pages land here; the extension handles them better.

### YouTube videos

**Recognised links:** `youtube.com/watch?v=`, `youtu.be/`, `/shorts/`, `/live/`, `m.` and `music.` hosts, and `youtube-nocookie.com/embed/`. Each is reduced to the 11-character video id; `source_url` is saved as `https://www.youtube.com/watch?v=<id>`, so every form of the same link finds the same clip. A `t=` in the pasted link is kept only for the dialog's preview.

**What's fetched, without an API key** (`crates/runtime/src/youtube.rs` fetches, a pure `crates/core/src/youtube.rs` parses; same rules as page clips: no cookies, 20 s, browser User-Agent):
1. **Card facts** from YouTube's public oEmbed endpoint (`/oembed?url=…&format=json`): title, channel, thumbnail. It's documented and stable, so the card still works when captions don't. The thumbnail goes through the media store like any clipped image.
2. **The caption list** from the player data: the watch page's embedded `ytInitialPlayerResponse` JSON; if that has no tracks, the same InnerTube `player` request the web player makes (the method open-source tools such as youtube-transcript-api use). This also gives the duration and the publish date.
3. **The track**: the video's language is the language of its auto-generated track, or else of the default track. Take the creator's track in that language; if there isn't one, the auto-generated one. If the language isn't English and an English track exists (creator's first, then auto-generated), it's kept as a second track. YouTube's machine translations are never used.
4. **The text**, fetched as `fmt=json3`: creator's captions give one timing per cue, auto-generated ones per word. HTML entities and `[Music]`-style tags are removed.

**When YouTube changes or blocks it.** Steps 2–4 are not a public API and will break now and then. Each failure has a reason (`no captions`, `sign-in required` for private, members-only or age-restricted videos, `live`, `blocked`, `unrecognised page`), and all of them end the same way: the clip is still saved as a video note with the card, and in the transcript's place "No captions available" with the reason and **Try Again**. Dropping an `.srt` or `.vtt` file onto the card fills the transcript from that file instead. A fix is a change to one parser with saved-page fixtures, shipped in an app update. There's no fallback service and no remote config: that would break the anti-goals.

**The note:**
- Title: the video title. Meta as for page clips, with `site` = "YouTube".
- Body, first line: `![Video title](wm-video://<hash>)`, where the hash is SHA-256 of the canonical URL, so it fits the existing 64-character media references. A new `MediaKind::Video` is never sent to the transcription queue. The rest of the body is the user's own notes.
- The editor draws the line as a **video card**: thumbnail with duration, title, "Channel · 18:42 · 12 Dec 2026", which track the transcript is from, and Open on YouTube, Copy Transcript, Insert into Note. Clicking the thumbnail opens the video in the browser.
- Under the card, the **transcript**, read-only and collapsible, made from the note's `media` map, the same `MediaText::Transcript` recordings use. Cues are grouped into paragraphs at pauses over 2 seconds or about every 30 seconds; each paragraph begins with its timestamp. A Tiếng Việt · English switch shows when there's a second track.
- **Clicking a timestamp** opens `https://www.youtube.com/watch?v=<id>&t=<seconds>s` in the default browser.
- **Why no player:** playing in the app means embedding YouTube's iframe, which loads YouTube's scripts and tracking cookies into a note (against the no-remote-content anti-goal), needs the network anyway, and runs differently in WKWebView and Tauri's webviews. Downloading the stream breaks YouTube's terms. The browser already plays the video well, and with `t=` it starts at the right second.

**Data model (core and Loro):**
- `MediaText::Transcript` gains an optional `extra` track (language, text, words) and an optional `track` label (`creator` or `auto`). Old notes still parse.
- A new **`sources` map** in the note's Loro doc, keyed by the media hash like `media`: `{ kind: youtube | podcast, url, title, channel or show, duration_ms, published_at, thumbnail (image hash), guid }`. It syncs and merges with the note, is sealed with the body when the note is locked, and doesn't move `updated_at`. Added to shared rules §3.

### Podcasts

**Three ways in:**
- **Drop an audio file** (MP3, M4A) on the note list or sidebar, or pick it with ⇧⌘I: it becomes a new podcast note. Title, show and artwork come from the file's tags (the `lofty` crate in the runtime), otherwise the file name. Dropping audio into an open note is still a recording card in that note, as the recordings design says.
- **Paste an episode URL** in Clip from URL. The runtime follows it to an audio enclosure: a direct audio URL; a page with an RSS `<link rel="alternate">` whose items match the page; `og:audio`; or an Apple Podcasts link, resolved through the public iTunes lookup (no key). Spotify episodes have no public audio file and say so.
- **Paste a feed URL**: the dialog lists its episodes, newest first, with date, length, size and a search field. Episodes already in Waymark show "In Waymark". You pick one or more (up to 10 at a time); each becomes its own note. The feed isn't remembered. Feeds are parsed with `feed-rs`.

**Import:** the audio downloads with progress ("Downloading 34 of 58 MB", cancellable) and is stored with the media store's existing checks: sniffed, M4A, MP3 or WAV, up to 200 MB. Longer episodes are refused with that message. On the iPhone over cellular, episodes over 50 MB ask first. The download runs while the app is open.

**The note:** the existing recording card on the first line (`![Episode title](wm-audio://<hash>)`), with the episode's show notes below it as Markdown, converted like an article. Meta: `source_url` (the episode page, else the enclosure), `site` (the show), `clipped_at`. A `sources` entry with `kind: podcast` marks the audio as a podcast and holds the show, date, guid and artwork. It's the only thing that tells a podcast from a recording.

**Transcription:** the existing `MediaTextQueue` picks it up like any recording: Apple Speech, on the device, on the Mac and iPhone. The language is the feed's `<language>`, else Settings › Recording › Transcription language. Playback, the playing panel, word highlighting, speed and Insert into Note are the recording ones, unchanged. Tauri imports and plays podcasts, but can't transcribe. The card says "Transcript comes from your Mac or iPhone" until one of them transcribes it and the transcript arrives by sync.

### Timestamps as citations

- **Copy Quote with Link** (⇧⌘C, the PDF quote command, when the transcript has focus) on selected transcript text gives a blockquote ending in its source:
  > the answer is almost always a paraphrase…
  > — [TOEIC Listening Part 3, 2:47](https://www.youtube.com/watch?v=<id>&t=167s)

  For a podcast the link is `waymark://audio/<note-id>?t=167` (plus `&m=<first 8 of the hash>` when the note has more than one recording). It opens the note with the player at that second, paused. Waymark's editors show such a blockquote as a quote card, like PDF quotes; anywhere else it's an ordinary quote with a link.
- **Break Down and the AI assistant** (their designs are being written alongside this one) cite spoken sources with these same links. When they split a video or podcast into cards, or answer from a transcript, each card or claim carries the timestamp of the paragraph it came from. The core gives them the transcript as timestamped paragraphs, so no feature has to work out timings itself.

### Already clipped

- The index gains a `source_url` column with a normalised address: host lowercased; `#fragment`, `utm_*`, `fbclid`, `gclid`, `ref` and the trailing slash dropped.
- Before saving, the dialog or popup looks it up among untrashed notes. A match shows "Already clipped on 24 Dec · Client work" with Open (the existing note) or Clip Again (a new note; the old one is left alone). Nothing is merged or overwritten.
- A locked clip still matches (meta is copied into `locked_notes`); the banner shows its title only.

### Core and runtime

- **Extraction (`crates/core/src/clip.rs`, pure, no network):** `extract(html, url, mode) -> Article { title, site, byline, excerpt, markdown, images }`, using `dom_smoothie` (a Rust port of Mozilla Readability) and `htmd` (a Turndown-style HTML-to-Markdown converter). Both are pure Rust and build for iOS; tests run on saved HTML fixtures.
- **Fetching (`crates/runtime`, which already has `ureq` with rustls and the proxy settings sync uses):** `clip_url(url, notebook, tags, mode)`. `http`/`https` only, 5 redirects, 20-second timeout, 10 MB of HTML, a browser User-Agent, no cookies. Images download four at a time; the job can be cancelled. It saves with the existing `create_complete_note` plus the three meta keys and returns the note id.
- The runtime is shared by the Mac (through `waymark-ffi`), the iPhone and Tauri, so all three get the same clipper.

### The extension's port

The existing agent endpoint (`agent::serve`) is newline-delimited JSON over raw TCP on a random port, and its token can call every agent tool. A browser can't speak it and shouldn't hold that token. So the runtime adds a separate **clip listener**, off until the user turns it on:
- HTTP/1.1 on `127.0.0.1` only, port 47600 or else the first free one up to 47609; the extension probes the same ten.
- Only `chrome-extension://` and `moz-extension://` origins are accepted, and CORS names only that origin.
- Routes: `GET /hello` (no token; app name and version), `POST /pair`, `GET /notebooks` (notebooks and tags), `POST /check` (the already-clipped lookup), `POST /clip`, `POST /open` (show a note in the app). All but the first two need `Authorization: Bearer <token>`, compared in constant time as `agent::serve` does.
- `POST /clip` carries `{ title, url, site, mode, markdown, notebook, tags, images: [{ ref, url, data? }] }`: image bytes the extension fetched with the page's own access, or just a URL for the app to fetch. At most 60 MB per request; media-store limits per image.
- **Pairing:** Settings › Clipper shows a code like `K7QM-2XRF`, single use, good for 10 minutes. The extension's first popup asks for it and exchanges it for a 32-byte per-browser token; the app keeps only its hash. Settings lists paired browsers ("Chrome on this Mac, paired 24 Dec") with Remove. Per device, not synced (shared rules §6).

### Browser extension (`extension/` at the repo root)

- One Manifest V3 codebase for Chrome, Edge and Firefox. Permissions: `activeTab`, `scripting`, `storage`, `contextMenus`; the only host permission is `http://127.0.0.1/*`. Readability.js and Turndown (with GFM) are bundled at fixed versions.
- **Popup** (toolbar button or Alt+Shift+K): editable title; Article · Selection · Bookmark (Selection preselected when the page has one); a preview with word and image counts; notebook (Inbox, then last used); tags completing from the vault; the already-clipped banner; Clip (Ctrl/⌘+Enter). Afterwards: "Saved to Inbox · Open in Waymark".
- **Context menu:** "Clip selection to Waymark" and "Clip link to Waymark" (the link's target as a bookmark).
- **Other states:** app not running ("Open Waymark, then try again"); not paired or token revoked (the code field); browser pages (Clip disabled, "Browser pages can't be clipped").

### Mac

- **File › Clip from URL… (⇧⌘K)**, free under shared rules §7, next to ⌘K Link.
- The dialog: a URL field (prefilled from the clipboard), fetched as soon as the URL is valid; a YouTube link previews the card and "Captions: Tiếng Việt (creator), English" with Video/Bookmark; a feed shows the episode list; a preview with the editable title, site, the opening paragraphs and images, "1,840 words · 6 images"; Article/Bookmark; notebook; tags; the already-clipped banner. Clip (↩) saves and opens the note. While images download: "Saving images 3 of 6"; Cancel discards the whole clip.
- **A new Settings tab, Clipper** (after Export in the shared rules' list): "Allow the browser extension" (off by default) with the port in use, the pairing code with Refresh, paired browsers with Remove, the default notebook for clips, and links to the extension stores once published.
- The source chip sits in the note header; the note list shows a small globe for notes with `source_url`, a ▶ for videos and headphones for podcasts.

### iPhone

- "Clip from URL" in the new-note menu, next to New Note and Record. It handles YouTube, episode and feed links like the Mac. Timestamps open the YouTube app if it's installed, else Safari. Audio files come in through Files › Import. The URL field has a `PasteButton` (no iOS paste prompt), and says "Copy a link in Safari, then paste it here", because there's no Share extension until signing.
- Preview, notebook, tags and banner as on the Mac, in a sheet. The fetch runs on the phone; the phone has no clip listener.
- The later Share extension calls the same runtime `clip_url` (a separate design).

### Tauri (Windows/Linux)

"Clip from URL…" in the File menu and command palette (Ctrl+Shift+K), with the same dialog in SolidJS. It runs the same runtime, so the extension pairs with it the same way; its Settings screen gets a Clipper group. YouTube clips work completely there (captions are fetched, not transcribed); podcasts wait for an Apple device to transcribe them.

The extension, on a YouTube watch page, offers Video and Bookmark and sends only the URL; the app fetches the captions as Clip from URL does.

### Agents and MCP

- New tool `clip_url(url, notebook?, tags?, mode?: article|bookmark)` in `tools.rs`. A YouTube link makes a video note with its transcript (`bookmark` gives the card only), and the result says which track was used or why there are no captions. Feed and episode URLs return an error that points to Clip from URL: downloading a 200 MB episode and queueing an hour of transcription is the user's call. It returns the note's id, title and image count, and warns in the result if the URL was clipped before; it still clips.
- It's an agent edit (shared rules §5): the agent mark and an `AgentEdit` with an empty `before`. The existing `undo_agent_edit` sends an agent-created note with nothing of the user's to Trash.
- No clips into Personal unless Settings › Agents allows it.
- **No private addresses for agents:** loopback, link-local, RFC 1918, fc00::/7 and `.local` are refused, checked after DNS and on every redirect, so an agent can't pull local services into a note. The user's own Clip from URL may fetch them (intranet pages are fine).
- `read_note` shows `source_url` and `site` in its header. For videos and podcasts its `## Transcript:` section is timestamped paragraphs (`[2:47] …`) with the citable link format in the heading, so agents can cite the second. `search_notes` results carry `found_in: video | podcast`. Clips from the extension or the dialog are the user's and get no agent mark.

### Search, export folder

- Search: `site:` matches `site` and the host of `source_url` (`site:react.dev`, `site:youtube.com`); `is:clip` finds notes with a `source_url`; the URL's words are indexed with the title, so pasting a URL finds its clip.
- Transcripts: the FTS table gains `video_text` and `podcast_text` columns beside `transcript`. `index_note` puts each transcript in the column for its `sources` kind (none = recording), with the English track included. `FoundIn` gains `Video` and `Podcast`, labelled "Found in video" and "Found in podcast", checked after image and recording. Opening a hit scrolls a video's transcript to the matched paragraph, or opens a podcast's player there, paused. New qualifiers: `is:video`, `is:podcast`. The index is a cache; a schema bump rebuilds it.
- Export: the YAML front matter gains `source_url`, `clipped_at` (ISO date) and `site` when set (Obsidian's Web Clipper uses `source` for the same idea). One-off exports show the source line under the title. A video card is exported as a linked thumbnail, `[![Title](images/<hash>.jpg)](https://www.youtube.com/watch?v=<id>)`, followed by `## Transcript` with each timestamp as a link. Podcasts are exported like recordings, plus `site`.

### Locked notes, Personal, sync

- Clips are never created locked. A clip the user locks follows the normal rules: the chip and the three keys stay visible (meta is copied into `locked_notes`); body and images are sealed.
- The extension lists Personal only while the Personal space is open in the app. A clip there follows Personal's rules (no export folder; agents only if allowed).
- Locked video and podcast notes: the `sources` entry and the transcripts are sealed with the body. Only the title, chip and meta keys stay visible, and the transcripts leave search.
- Sync: nothing new. Meta rides in the Loro `meta` map, and `sources` in the note's doc. Images and podcast audio are media blobs and sync through the server and folder like any image or recording. Pairings and the listener stay on the device.

## Left to the builder

- Extraction tuning: no site-specific fixes, but fixtures for ~20 common sites (news, docs, Medium, Substack, GitHub READMEs).
- Lazy-loaded `data-src` images, in both the extension and the core.
- Packaging for the Chrome Web Store and Firefox Add-ons (AMO); until then, load unpacked, with instructions linked from Settings.
- If `dom_smoothie` or `htmd` falls short of Readability/Turndown, swap the crate; `extract` keeps its signature.
- The exact iPhone sheet layout.
- The InnerTube client and request details, and handling YouTube's EU consent page. Watch for YouTube asking for proof-of-origin tokens; if it does, captions fail with `blocked` until a fix ships.
- Long podcast transcription on macOS 15's `SFSpeechRecognizer`: chunk the file if it has a length limit.
- How the paragraph grouping reads in Vietnamese, which auto-captions often leave without punctuation.

## Calls made by Claude (not by the user)

- `dom_smoothie` + `htmd` in a pure `clip.rs`; fetching in the runtime with its `ureq`.
- The extension sends the extracted content and image bytes; the app doesn't re-fetch the page.
- A separate HTTP clip listener (127.0.0.1:47600–47609, off by default, extension origins only), because the agent endpoint is raw TCP with an all-tools token.
- Pairing with a 10-minute single-use code, exchanged for a revocable per-browser token, hashed, kept on this device.
- `source_url`, `clipped_at` and `site` as new meta keys; `source` isn't reused.
- At most 40 images per clip; failures become links; no remote images.
- Duplicates by normalised URL among untrashed notes; Clip Again makes a second note.
- Under 200 characters → offer Save as Bookmark.
- ⇧⌘K (Mac), Ctrl+Shift+K (Tauri), Alt+Shift+K (extension popup); Settings › Clipper as a new Mac tab after Export.
- Agents' `clip_url` refuses private addresses and warns about, but doesn't block, duplicates.
- No offline queue in the extension; Selection only in the extension.
- Search qualifiers `site:` and `is:clip`; the source goes into export front matter.
- YouTube captions without a key: oEmbed for the card, player data (watch page, then InnerTube) for tracks, `json3` for the text; one parser in a pure core module with fixtures.
- Track choice: the creator's captions, else auto-generated, in the video's language; an English track kept as `extra` if it exists; machine translations never used.
- On failure: still a video note, "No captions available" with the reason, Try Again, and `.srt`/`.vtt` drop as a manual fallback. No fallback service.
- `wm-video://<sha256 of canonical URL>` and `MediaKind::Video`; transcripts stay in `media`; a new synced `sources` map holds video and podcast facts and is what marks audio as a podcast.
- No in-app player; timestamps open `watch?v=…&t=…s` in the browser (the YouTube app on iPhone).
- Podcasts: a drop on the list makes a podcast note, a drop in a note stays a recording; episode URL resolution includes Apple Podcasts via iTunes lookup; feeds are a one-time pick of up to 10 episodes; the 200 MB media limit applies; 50 MB cellular prompt.
- Podcast transcription language from the feed's `<language>`.
- FTS columns `video_text` and `podcast_text`; "Found in video" and "Found in podcast"; `is:video`, `is:podcast`.
- Citations: YouTube `t=` links and `waymark://audio/<note-id>?t=`; ⇧⌘C reused for Copy Quote with Link in transcripts; Break Down and the assistant use the same links.
- Agents' `clip_url` takes YouTube but not podcasts; `read_note` gives timestamped paragraphs.
