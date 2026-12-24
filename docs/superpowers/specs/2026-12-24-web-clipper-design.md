# Web clipper: design

Status: draft (Claude's calls under delegation, 2026-12-24; awaiting the user's review)
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.

## Why

Heptabase lets you save a web page into your notes, and the user wants the same in Waymark: an article they're reading for an ETS practice set, a library's docs page for client work, or a blog post about CRDTs for Waymark itself. Today they copy and paste, which loses the images and the link back to the page. A clip should become a normal Markdown note that remembers where it came from.

## Goals / Non-goals / Anti-goals

Goals:
- Save a page as a readable note: title, article text as Markdown, images stored in the media store, a link back to the source.
- Three ways in: Clip from URL inside the app (all platforms, iPhone included), a browser extension for Chrome, Edge and Firefox, and agents (`clip_url`).
- Clip the whole article, only the selection, or a bookmark.
- Warn before clipping the same page twice.

Non-goals (for now):
- An iPhone Share extension. It needs an App Group, and an App Group needs signing. Until the app is signed, the iPhone uses Clip from URL with the URL on the clipboard.
- Safari. It comes later through Xcode's web extension converter, once the app is signed.
- Highlights or annotations on the live page, re-fetching a page to update a clip, and saving full-page snapshots (PDF, MHTML).
- An offline queue in the extension. If the app isn't running, the extension says so.

Anti-goals:
- No Waymark server and no third-party service ever sees the URL or the page. Every fetch and every extraction runs on the user's device.
- No remote content left in a note: a clip never loads images or scripts from the web when it's opened.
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
- The dialog: a URL field (prefilled from the clipboard), fetched as soon as the URL is valid; a preview with the editable title, site, the opening paragraphs and images, "1,840 words · 6 images"; Article/Bookmark; notebook; tags; the already-clipped banner. Clip (↩) saves and opens the note. While images download: "Saving images 3 of 6"; Cancel discards the whole clip.
- **A new Settings tab, Clipper** (after Export in the shared rules' list): "Allow the browser extension" (off by default) with the port in use, the pairing code with Refresh, paired browsers with Remove, the default notebook for clips, and links to the extension stores once published.
- The source chip sits in the note header; the note list shows a small globe for notes with `source_url`.

### iPhone

- "Clip from URL" in the new-note menu, next to New Note and Record. The URL field has a `PasteButton` (no iOS paste prompt), and says "Copy a link in Safari, then paste it here", because there's no Share extension until signing.
- Preview, notebook, tags and banner as on the Mac, in a sheet. The fetch runs on the phone; the phone has no clip listener.
- The later Share extension calls the same runtime `clip_url` (a separate design).

### Tauri (Windows/Linux)

"Clip from URL…" in the File menu and command palette (Ctrl+Shift+K), with the same dialog in SolidJS. It runs the same runtime, so the extension pairs with it the same way; its Settings screen gets a Clipper group.

### Agents and MCP

- New tool `clip_url(url, notebook?, tags?, mode?: article|bookmark)` in `tools.rs`. It returns the note's id, title and image count, and warns in the result if the URL was clipped before; it still clips.
- It's an agent edit (shared rules §5): the agent mark and an `AgentEdit` with an empty `before`. The existing `undo_agent_edit` sends an agent-created note with nothing of the user's to Trash.
- No clips into Personal unless Settings › Agents allows it.
- **No private addresses for agents:** loopback, link-local, RFC 1918, fc00::/7 and `.local` are refused, checked after DNS and on every redirect, so an agent can't pull local services into a note. The user's own Clip from URL may fetch them (intranet pages are fine).
- `read_note` shows `source_url` and `site` in its header. Clips from the extension or the dialog are the user's and get no agent mark.

### Search, export folder

- Search: `site:` matches `site` and the host of `source_url` (`site:react.dev`); `is:clip` finds notes with a `source_url`; the URL's words are indexed with the title, so pasting a URL finds its clip.
- Export: the YAML front matter gains `source_url`, `clipped_at` (ISO date) and `site` when set (Obsidian's Web Clipper uses `source` for the same idea). One-off exports show the source line under the title.

### Locked notes, Personal, sync

- Clips are never created locked. A clip the user locks follows the normal rules: the chip and the three keys stay visible (meta is copied into `locked_notes`); body and images are sealed.
- The extension lists Personal only while the Personal space is open in the app. A clip there follows Personal's rules (no export folder; agents only if allowed).
- Sync: nothing new. Meta rides in the Loro `meta` map; images are media blobs and sync through the server and folder like any image. Pairings and the listener stay on the device.

## Left to the builder

- Extraction tuning: no site-specific fixes, but fixtures for ~20 common sites (news, docs, Medium, Substack, GitHub READMEs).
- Lazy-loaded `data-src` images, in both the extension and the core.
- Packaging for the Chrome Web Store and Firefox Add-ons (AMO); until then, load unpacked, with instructions linked from Settings.
- If `dom_smoothie` or `htmd` falls short of Readability/Turndown, swap the crate; `extract` keeps its signature.
- The exact iPhone sheet layout.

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
