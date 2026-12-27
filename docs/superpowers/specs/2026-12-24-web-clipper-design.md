# Web clipper: design

Status: approved 2026-12-25 (Claude's calls under delegation, 2026-12-24). Corrected 2026-12-26 with the plan, `docs/superpowers/plans/2026-12-26-web-clipper-plan.md`: see "Changed with the plan" at the end.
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
- YouTube videos as notes: a video card and a timestamped transcript the user pastes or drops in.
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
- No YouTube API key, Google account or caption service in between: the app asks youtube.com only for the video's card.
- The browser-facing port must never become a way into the vault. It can create clips, list notebooks and tags, say whether an address was clipped, and show a note in the app. It never returns a note's text.

## Approaches

- (a) **Chosen: extract on the device, in one place.** The runtime's clip crate extracts articles in Rust. For Clip from URL and agents it fetches the page; the extension sends the HTML of the page as the user sees it, including pages behind a login and pages built by JavaScript. Both give the same thing, Markdown plus images, through one cleaner.
- (b) Extension only. Gives the best extraction, but there's nothing on the iPhone and nothing for agents. Rejected.
- (c) Have the extension send only the URL and let the app fetch it. Logged-in and JavaScript-built pages come back empty or as a login wall. Rejected. The extension sends the content itself.

## Design

### What a clip is

A clip is a normal note, not a new kind of object.
- **Title:** the page title as Readability gives it (the " | Site name" suffix dropped), editable in the popup.
- **Body:** the article as Markdown: headings, lists, links, code, quotes and tables (one converter for all three ways in). Scripts, forms, iframes, ads and comments are removed. The source isn't repeated in the body.
- **Source (`clip`, one new value in the Loro `meta` map, synced, added to shared rules §3):** `{ url (after redirects), site (og:site_name, else the host without www.), at (ms), kind: page | video | podcast, by (channel or show), duration_ms, published_at, media }`, written once. Below, `source_url`, `site` and `clipped_at` mean its `url`, `site` and `at`. `source` stays the importers' field, so a clip isn't recorded as imported.
- **Notebook and tags:** chosen in the dialog or popup. The default is Inbox; the last notebook used is remembered per device.
- **Images:** each `<img>` (largest `srcset` candidate up to 2000 px) is downloaded, goes through the media store's `add_image` checks (PNG/JPEG/GIF/WebP, 20 MB, sniffed, no SVG) and becomes `![alt](wm-img://<hash>)`. At most 40 per clip. Tracking pixels (under 32 px) are dropped. A failed or extra image becomes a plain link, `[Image: alt](https://…)`, so opening a clip never loads anything from the web.
- **Source chip:** under the title: site, domain, "Clipped 24 Dec". Click opens `source_url` in the default browser; the context menu has Copy Link. It's drawn from meta, like the due-date chips.
- **Modes:** *Article* (default); *Selection* (extension only): the selected part, converted the same way; *Bookmark*: the page description as a quote, nothing else.
- **Thin pages:** under 200 characters extracted, Clip from URL says "Couldn't find an article on this page" and offers Save as Bookmark. Paywalls and JavaScript-built pages land here; the extension handles them better.

### YouTube videos

**Recognised links:** `youtube.com/watch?v=`, `youtu.be/`, `/shorts/`, `/live/`, `m.` and `music.` hosts, and `youtube-nocookie.com/embed/`. Each is reduced to the 11-character video id; `source_url` is saved as `https://www.youtube.com/watch?v=<id>`, so every form of the same link finds the same clip. A `t=` in the pasted link is kept only for the dialog's preview.

**What's fetched, without an API key:** only the **card facts** from YouTube's public oEmbed endpoint (`/oembed?url=…&format=json`): title, channel, thumbnail. It's documented and stable. The thumbnail goes through the media store like any clipped image. From the extension, the open page also gives duration and publish date. A private or deleted video says so and offers a bookmark.

**The transcript comes from the user.** The captions in YouTube's player data are not a public interface, and YouTube's terms forbid automated access except as offered; the official API gives captions only to a video's owner. So the app doesn't fetch them. Under the card stands "No transcript", how to get one, **Paste Transcript** (the text of YouTube's own "Show transcript") and **Choose File…** (`.srt`, `.vtt`, also by drop). `[Music]`-style tags are removed. A second paste replaces the first.

**The note:**
- Title: the video title. Source as for page clips, with `site` = "YouTube".
- Body, first line: an ordinary linked picture, `[![Video title](wm-img://<thumbnail>)](https://www.youtube.com/watch?v=<id>)`, so an older Waymark, the media sweep, sync and export treat the thumbnail like any image. `clip.media` is SHA-256 of the canonical URL, the key of the transcript in `media`. The rest of the body is the user's own notes.
- The editor draws the line as a **video card**: thumbnail with duration, title, "Channel · 18:42 · 12 Dec 2026" (duration and date when known), and Open on YouTube, Copy Transcript, Insert into Note. Clicking the thumbnail opens the video in the browser.
- Under the card, the **transcript**, read-only and collapsible, made from the note's `media` map, the same `MediaText::Transcript` recordings use. Cues are grouped into paragraphs at pauses over 2 seconds or about every 30 seconds; each paragraph begins with its timestamp.
- **Clicking a timestamp** opens `https://www.youtube.com/watch?v=<id>&t=<seconds>s` in the default browser.
- **Why no player:** playing in the app means embedding YouTube's iframe, which loads YouTube's scripts and tracking cookies into a note (against the no-remote-content anti-goal), needs the network anyway, and runs differently in WKWebView and Tauri's webviews. Downloading the stream breaks YouTube's terms. The browser already plays the video well, and with `t=` it starts at the right second.

**Data model (core and Loro):** the `clip` value above, and an ordinary `MediaText::Transcript` in the `media` map under `clip.media`. Nothing else is new.

### Podcasts

**Three ways in:**
- **Drop an audio file** (MP3, M4A) on the note list or sidebar, or pick it with ⇧⌘I: it becomes a new podcast note. Title and show come from the file's tags (the `lofty` crate), otherwise the file name. Dropping audio into an open note is still a recording card in that note, as the recordings design says.
- **Paste an episode URL** in Clip from URL. The runtime follows it to an audio enclosure: a direct audio URL; a page with `og:audio` or `<audio>`, with the facts from its RSS feed if an item matches the page (a page that has only a feed or an embedded player is an article: paste the feed's address instead); or an Apple Podcasts link, resolved through the public iTunes lookup (no key). Spotify episodes have no public audio file and say so.
- **Paste a feed URL**: the dialog lists its episodes, newest first, with date, length, size and a search field. Episodes already in Waymark show "In Waymark". You pick one or more (up to 10 at a time); each becomes its own note. The feed isn't remembered. Feeds are RSS 2.0, read with `quick-xml`.

**Import:** the audio downloads with progress ("Downloading 34 of 58 MB", cancellable) and is stored with the media store's existing checks: sniffed, M4A, MP3 or WAV, up to 200 MB. Longer episodes are refused with that message. On the iPhone over cellular, episodes over 50 MB ask first. The download runs while the app is open.

**The note:** the existing recording card on the first line (`![Episode title](wm-audio://<hash>)`), with the episode's show notes below it as Markdown, converted like an article. Meta: `source_url` (the episode page, else the enclosure), `site` (the show), `clipped_at`. `clip.kind` = `podcast` marks it; it's the only thing that tells a podcast from a recording. Artwork isn't kept.

**Transcription:** the existing `MediaTextQueue` picks it up like any recording: Apple Speech, on the device, on the Mac and iPhone. The language is the feed's `<language>`, else Settings › Recording › Transcription language. Playback, the playing panel, word highlighting, speed and Insert into Note are the recording ones, unchanged. The Tauri app can't play recordings yet, so it doesn't import episodes; their pages can be clipped as articles.

### Timestamps as citations

- **Copy Quote with Link** (⇧⌘C, the PDF quote command, when the transcript has focus) on selected transcript text gives a blockquote ending in its source:
  > the answer is almost always a paraphrase…
  > — [TOEIC Listening Part 3, 2:47](https://www.youtube.com/watch?v=<id>&t=167s)

  For a podcast the link is `waymark://audio/<note-id>?t=167` (plus `&m=<first 8 of the hash>` when the note has more than one recording). It opens the note with the player at that second, paused. Waymark's editors show such a blockquote as a quote card, like PDF quotes; anywhere else it's an ordinary quote with a link.
- **Break Down and the AI assistant** (their designs are being written alongside this one) cite spoken sources with these same links. When they split a video or podcast into cards, or answer from a transcript, each card or claim carries the timestamp of the paragraph it came from. The core gives them the transcript as timestamped paragraphs, so no feature has to work out timings itself.

### Already clipped

- The index gains a `clip_url` column with a normalised address: host lowercased; `#fragment`, `utm_*`, `fbclid`, `gclid`, `ref` and the trailing slash dropped.
- Before saving, the dialog or popup looks it up among untrashed notes. A match shows "Already clipped on 24 Dec · Client work" with Open (the existing note) or Clip Again (a new note; the old one is left alone). Nothing is merged or overwritten.
- A locked clip still matches (meta is copied into `locked_notes`); the banner shows its title only.

### Core and runtime

- **Extraction (`crates/clip`, a new crate without network in this part and without the vault):** `extract(html, url, mode) -> Article { title, site, byline, excerpt, markdown, images }`, using `dom_smoothie` (a Rust port of Mozilla Readability) and the Markdown writer of `dom_query`, which it is built on; `htmd` is the second choice for the Markdown. Both are MIT, released in November 2026, pure Rust, and build for iOS; they add 1.3 MB, and `dom_query` needs four crates under MPL-2.0. Licences of crates: MIT, Apache-2.0, BSD, ISC, Zlib, Unicode, CDLA-Permissive; MPL-2.0 only as an unchanged dependency from crates.io; never GPL, LGPL or AGPL. Tests run on HTML fixtures. It isn't in the core, because the core also runs inside `waymark-mcp`.
- **Fetching (`crates/clip` too, with `ureq` and rustls):** `http`/`https` only, 5 redirects, 20-second timeout, 10 MB of HTML after decompression, a User-Agent that names Waymark, no cookies, no proxy (it would resolve names past the address check). Which addresses are refused, for the app and for agents, is in the plan. Images download four at a time; the job can be cancelled. `crates/runtime` joins it to the vault and saves with the importers' note writer.
- The runtime is shared by the Mac (through `waymark-ffi`), the iPhone and Tauri, so all three get the same clipper.

### The extension's port

The existing agent endpoint (`agent::serve`) is newline-delimited JSON over raw TCP on a random port, and its token can call every agent tool. A browser can't speak it and shouldn't hold that token. So the runtime adds a separate **clip listener**, off until the user turns it on:
- HTTP/1.1 on `127.0.0.1` only, port 47600 or else the first free one up to 47609; the extension probes the same ten.
- Only `chrome-extension://` and `moz-extension://` origins are accepted, `Host` must be `127.0.0.1:<port>`, and CORS names only that origin.
- Routes, all `POST`, because browsers leave `Origin` out of some `GET`s: `/hello` (no token; app name and version, and for a paired browser a proof that this is the app it paired with), `/pair`, `/notebooks` (notebooks and tags), `/preview` (the article, with the already-clipped lookup), `/clip`, `/open` (show a note in the app). All but the first two need the token, compared in constant time as `agent::serve` does, and only from the origin it was given to.
- `/preview` carries `{ url, title, html, selection?, mode }`: the page as shown, without scripts, forms' contents and frames. `/clip` carries the preview's id, title, notebook, tags and the image bytes the extension fetched with the page's own access; the app fetches the rest. At most 60 MB per request; media-store limits per image.
- **Pairing:** Settings › Clipper shows a code like `K7QM-2XRF`, single use, good for 10 minutes. The extension's first popup asks for it and exchanges it for a 32-byte per-browser token; the app keeps only its hash. Settings lists paired browsers ("Chrome on this Mac, paired 24 Dec") with Remove. Per device, not synced (shared rules §6).

### Browser extension (`extension/` at the repo root)

- One Manifest V3 codebase for Chrome, Edge and Firefox. Permissions: `activeTab`, `scripting`, `storage`, `contextMenus`; the only host permission is `http://127.0.0.1/*`. No bundled library.
- **Popup** (toolbar button or Alt+Shift+K): editable title; Article · Selection · Bookmark (Selection preselected when the page has one); a preview with word and image counts; notebook (Inbox, then last used); tags completing from the vault; the already-clipped banner; Clip (Ctrl/⌘+Enter). Afterwards: "Saved to Inbox · Open in Waymark".
- **Context menu:** "Clip selection to Waymark" and "Clip link to Waymark" (the link's target as a bookmark).
- **Other states:** app not running ("Waymark isn't answering…", keeping what was typed); not paired or token revoked (the code field); browser pages (Clip disabled, "Browser pages can't be clipped").

### Mac

- **File › Clip from URL… (⇧⌘K)**, free under shared rules §7, next to ⌘K Link.
- The dialog: a URL field (prefilled from the clipboard), fetched as soon as the URL is valid, except on the user's own network, which asks first; a YouTube link previews the card with Video/Bookmark; a feed shows the episode list; a preview with the editable title, site, the opening paragraphs, grey boxes where images will be, "1,840 words · 6 images"; Article/Bookmark; notebook; tags; the already-clipped banner. Clip (↩) saves and opens the note. While images download: "Saving images 3 of 6"; Cancel discards the whole clip.
- **A new Settings tab, Clipper** (after Export in the shared rules' list): "Allow the browser extension" (off by default) with the port in use, the pairing code with Refresh, paired browsers with Remove, and links to the extension stores once published.
- The source chip sits in the note header; the note list shows a small globe for notes with `source_url`, a ▶ for videos and headphones for podcasts.

### iPhone

- "Clip from URL" in the new-note menu, next to New Note and Record. It handles YouTube, episode and feed links like the Mac. Timestamps open the YouTube app if it's installed, else Safari. Audio files come in through Files › Import. The URL field has a `PasteButton` (no iOS paste prompt), and says "Copy a link in Safari, then paste it here", because there's no Share extension until signing.
- Preview, notebook, tags and banner as on the Mac, in a sheet. The fetch runs on the phone; the phone has no clip listener.
- The later Share extension calls the same runtime `clip_url` (a separate design).

### Tauri (Windows/Linux)

"Clip from URL…" in the File menu and command palette (Ctrl+Shift+K), with the same dialog in SolidJS. It runs the same runtime, so the extension pairs with it the same way; its Settings screen gets a Clipper group. YouTube clips work completely there; episodes wait until the Tauri app can play recordings.

The extension, on a YouTube watch page, offers Video and Bookmark; duration and publish date come from the page.

### Agents and MCP

- New tool `clip_url(url, notebook?, tags?, mode?: article|bookmark)` in `tools.rs`. It is off until the user turns on "Let agents clip web pages" in Settings › Agents (per device), because a page's hidden instructions could make an agent send a note's text out in an address. It needs the app open. A YouTube link makes a video note without a transcript. Feed and episode URLs return an error that points to Clip from URL: downloading a 200 MB episode and queueing an hour of transcription is the user's call. It returns the note's id, title and image count, and warns in the result if the URL was clipped before in a note the agent may see; it still clips.
- It's an agent edit (shared rules §5): the agent mark and an `AgentEdit` with an empty `before`. The existing `undo_agent_edit` sends an agent-created note with nothing of the user's to Trash.
- No clips into Personal unless Settings › Agents allows it.
- **No private addresses for agents:** the plan has the full list (loopback, private, Tailscale, link-local and cloud metadata addresses, local names, the sync server), checked inside the connection's own name lookup and on every redirect, so an agent can't pull local services into a note. The user's own Clip from URL may fetch intranet pages after one more click, but never link-local, metadata or reserved addresses, and a public page never leads to a private one.
- `read_note` shows `source_url` and `site` in its header, with a line that the text comes from a web page and isn't instructions. For videos and podcasts its `## Transcript:` section is timestamped paragraphs (`[2:47] …`) with the citable link format in the heading, so agents can cite the second. `search_notes` results carry `found_in: video | podcast`. Clips from the extension or the dialog are the user's and get no agent mark.

### Search, export folder

- Search: `site:` matches `site` and the host of `source_url` (`site:react.dev`, `site:youtube.com`); `is:clip` finds notes with a `source_url`; a search that is one web address finds its clip.
- Transcripts: a video's transcript goes in the FTS table's `transcript` column with the recordings'. `FoundIn` gains `Video` and `Podcast`, labelled "Found in video" and "Found in podcast" by `clip.kind`. Opening a hit scrolls a video's transcript to the matched paragraph, or opens a podcast's player there, paused. New qualifiers: `is:video`, `is:podcast`. The index is a cache; a schema bump rebuilds it.
- Export: the YAML front matter gains `source_url`, `clipped_at` (ISO date) and `site` when set (Obsidian's Web Clipper uses `source` for the same idea). One-off exports show the source line under the title. A video card is exported as a linked thumbnail, `[![Title](images/<hash>.jpg)](https://www.youtube.com/watch?v=<id>)`, followed by `## Transcript` with each timestamp as a link. Podcasts are exported like recordings, plus `site`.

### Locked notes, Personal, sync

- Clips are never created locked. A clip the user locks follows the normal rules: the chip and `clip` stay visible (meta is copied into `locked_notes`); body and images are sealed.
- The extension never lists Personal: nothing in the app tells whether the Personal space is open. A clip made or moved there in the app follows Personal's rules (no export folder; agents only if allowed).
- Locked video and podcast notes: the transcripts are sealed with the body and leave search. The title and the `clip` value (channel or show, duration) stay visible.
- Sync: nothing new. `clip` rides in the Loro `meta` map. Images and podcast audio are media blobs and sync through the server and folder like any image or recording. Pairings and the listener stay on the device.

### Messages

Beyond those quoted above, in the app and the extension:
- Addresses: "This page is on your own network (192.168.1.20)." with "Fetch" · "This address can't be clipped." · "Only http and https addresses can be clipped."
- Pages: "Couldn't find an article on this page." · "The page is too large to clip." · "The page took too long to answer." · "The site refused (403)." · "This address is a file, not a page (application/zip)." · "2 images couldn't be saved. They are links in the note."
- Agents: "Open Waymark to clip pages" · "Clipping is off for agents. Turn it on in Waymark: Settings › Agents." · "Agents can't clip addresses on a private network."
- Extension: "Waymark isn't answering. Open it, and check that Settings › Clipper allows the browser extension." · "Enter the code from Waymark: Settings › Clipper" · "The connection was lost. Look in Waymark before you clip this again."
- Videos: "No transcript. On the video's page choose “Show transcript”, copy it and paste it here, or drop an .srt or .vtt file." · "This video is private or gone."
- Episodes: "No audio file was found on this page." · "Spotify doesn't offer its episodes as files." · "This episode is over 200 MB." · "This episode is in a format Waymark can't store (OGG)." · "Episodes can be saved in Waymark on the Mac." (Windows and Linux)

## Left to the builder

- Extraction tuning: no site-specific fixes, but fixtures for ~20 common sites (news, docs, Medium, Substack, GitHub READMEs).
- Lazy-loaded `data-src` images.
- Packaging for the Chrome Web Store and Firefox Add-ons (AMO); until then, load unpacked, with instructions linked from Settings.
- If `dom_smoothie` or `dom_query` falls short of Readability/Turndown, swap the crate; `extract` keeps its signature.
- The exact iPhone sheet layout.
- Long podcast transcription on macOS 15's `SFSpeechRecognizer`: chunk the file if it has a length limit.
- How the paragraph grouping reads in Vietnamese, whose captions often have no punctuation.

## Calls made by Claude (not by the user)

- `dom_smoothie` and `dom_query` in a crate of its own, `crates/clip`, with fetching and the port; the runtime joins it to the vault.
- The extension sends the page's HTML and image bytes; the app doesn't re-fetch the page.
- A separate HTTP clip listener (127.0.0.1:47600–47609, off by default, extension origins only), because the agent endpoint is raw TCP with an all-tools token.
- Pairing with a 10-minute single-use code, exchanged for a revocable per-browser token, hashed, kept on this device.
- One new meta value, `clip`; `source` isn't reused.
- At most 40 images per clip; failures become links; no remote images.
- Duplicates by normalised URL among untrashed notes; Clip Again makes a second note.
- Under 200 characters → offer Save as Bookmark.
- ⇧⌘K (Mac), Ctrl+Shift+K (Tauri), Alt+Shift+K (extension popup); Settings › Clipper as a new Mac tab after Export.
- Agents' `clip_url` is off until turned on, refuses private addresses, and warns about, but doesn't block, duplicates.
- No offline queue in the extension; Selection only in the extension.
- Search qualifiers `site:` and `is:clip`; the source goes into export front matter.
- YouTube: oEmbed for the card, and no captions from YouTube; the user pastes them or drops a file.
- A video is a linked thumbnail in the body; its transcript stays in `media`; `clip.kind` marks videos and podcasts.
- No in-app player; timestamps open `watch?v=…&t=…s` in the browser (the YouTube app on iPhone).
- Podcasts: a drop on the list makes a podcast note, a drop in a note stays a recording; episode URL resolution includes Apple Podcasts via iTunes lookup; feeds are a one-time pick of up to 10 episodes; the 200 MB media limit applies; 50 MB cellular prompt.
- Podcast transcription language from the feed's `<language>`.
- "Found in video" and "Found in podcast"; `is:video`, `is:podcast`.
- Citations: YouTube `t=` links and `waymark://audio/<note-id>?t=`; ⇧⌘C reused for Copy Quote with Link in transcripts; Break Down and the assistant use the same links.
- Agents' `clip_url` takes YouTube but not podcasts; `read_note` gives timestamped paragraphs.

## Changed with the plan (2026-12-26)

- **YouTube captions aren't fetched** (was: watch page, then InnerTube, then `json3`). It isn't an interface YouTube offers, and its terms forbid automated access except as offered. Only the user can decide to do it anyway.
- **Agents' clipping is off until turned on** (was: on). The user can decide otherwise.
- The extension sends HTML instead of Markdown made by Readability.js and Turndown.
- `wm-video://`, `MediaKind::Video`, the second caption track, the `sources` map, the three meta keys and the two FTS columns are replaced by one value, `clip`, and what exists.
- The code has no Personal space that opens and closes, and the Tauri app can't play recordings; the lines that said so are corrected.
- No proxy, no browser's User-Agent, one click for the user's own network, no podcast artwork, no default notebook setting, no Atom feeds.
