# Shortcuts actions and desktop widgets (Mac): design

Status: approved 2026-12-22
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.
Mockup: Waymark mockup canvas, board MacWidgets, approved 2026-12-22.

## Intent and why

Mac users automate with the Shortcuts app and glance at widgets. Shortcuts actions let developers wire Waymark into their own flows (log a bug from the clipboard, append to a daily log from a hotkey) without opening the app, and they come with Spotlight and Siri for free. Widgets put today's note and recent notes on the desktop. Widgets need a developer account (below), so they are designed now and ship later with the Share extension.

## Goals

1. **Shortcuts actions (ship now):** Add to Waymark, Append to Note, Search Waymark, Get Note, Open Note, Open Today's Note.
2. **Widgets (ship later):** small (Today's Note; or Quick note and Today buttons) and medium (recent notes; or notes with one status). Tapping opens Waymark at that note.

## Non-goals

- Large widgets, interactive widgets that edit notes, Lock Screen or iPhone widgets.
- Focus filters, Live Activities, Control Center controls.
- Shortcuts actions for notebooks, tags or settings management.

## Anti-goals

- Widgets never show more than a note's title and its first two lines, and never the text of notes in Trash or templates.
- No action may fail silently: if Waymark's notes are open in another app, or Waymark is still opening, the action says so.

## Constraints

- The Mac app is unsigned (ad-hoc), not sandboxed. **App Intents** (the Shortcuts actions) live in the main app and work unsigned.
- **Widget extensions must be sandboxed**, and to read data from the app they need a shared App Group container, which requires a signing team (Apple Developer account). Not yet confirmed by a test build; to be checked when widgets are planned.
- Only one process may open the vault (`vault.lock`).

## Approaches

For the actions: (1) **App Intents in the main app (picked)**: if Waymark isn't running, macOS launches it normally (Dock icon and its window; it stays open afterwards) and the intent runs against the open `Library`; (2) an Intents extension: separate process, would fight the vault lock. Rejected.

For widget data: (1) **a small snapshot file (picked)**: the app writes `widgets.json` (titles, first two lines, dates, status, agent mark, today's note id) into the App Group container after each library refresh, debounced; the widget only reads it. The widget never touches the vault, so no lock or keys are needed. (2) The widget opens the vault read-only: needs the lock, the keys and the Rust core in the extension. Rejected.

## Design

### Shortcuts actions (App Intents)

- **Add to Waymark**: text (required), title (default: first line), notebook (an entity from the notebook list; default Inbox), tags, template (an entity from the templates list, once templates ship). Returns the new Note. Creates the note as the user's edit, not an agent edit.
- **Append to Note**: note (entity, required), text (required), "on a new line" (default on). Returns the Note.
- **Search Waymark**: query (Waymark search syntax), limit (default 10). Returns a list of Notes.
- **Get Note**: note (entity). Returns title, text, tags, status, notebook, dates.
- **Open Note**: note (entity). Brings Waymark forward on that note (same path as a Spotlight result).
- **Open Today's Note**: opens or creates today's note (Templates design's rule).
- `NoteEntity` (id, title, notebook) with a query that searches titles, so pickers in Shortcuts can find notes. `NotebookEntity` likewise.
- App Shortcuts (zero-setup phrases for Spotlight and Siri): "New Waymark note", "Search Waymark", "Open today's Waymark note".
- Actions wait up to 20 s for the notes to finish opening (a cold launch can stop at the Keychain prompt for the sync key, which is visible because the window opens). Errors shown in Shortcuts: "Waymark is still opening. Answer any prompt in Waymark, then try again.", "Waymark's notes are open in another app.", "No note called …". Sync being locked doesn't block actions; local notes work.
- Search Waymark, Get Note and the note pickers never include notes in Trash or templates (a Shortcut can send note text anywhere).
- Actions that change notes run through `library.run` on the main actor, then refresh the lists, and tell any window showing that note through a new public "note changed" hook. A window whose editor has unsaved typing treats it like a sync or agent change (the existing reload banner and merge); otherwise it reloads in place.
- Open Note uses the same path as a Spotlight result (`library.openRequest`).
- Open Today's Note uses the Templates design's rule if templates have shipped; otherwise it opens or creates a blank note titled `YYYY-MM-DD` in Inbox.
- Code layout: intent logic lives in WaymarkKit and is tested there against a temp vault; the intent and entity types themselves are thin wrappers in the app target (App Intents metadata is only extracted from the app target). Shortcuts finds the actions through the installed app; the plan includes a hand check with the DMG-installed copy in /Applications.

### Widgets (later)

- `WaymarkWidgets` extension (sandboxed, App Group `<team>.app.waymark`), timeline provider reads `widgets.json`; reload requested by the app after it writes the file (`WidgetCenter.reloadAllTimelines`, debounced 30 s).
- Small "Today": today's note title (date), first two lines, edited time; empty state "No note yet · Tap to start". Small "Quick note": one tap target that opens the quick capture panel (small widgets have a single tap target; no interactive buttons).
- Medium "Recent": 4 most recent notes with the agent dot; Medium "Status": up to 5 notes with a chosen status (widget configuration: Active, On hold, Completed, Dropped) and the count.
- Links use a new `waymark://` URL scheme (`note/<id>`, `today`, `capture`), registered in the app's Info.plist; new work, built with the widgets.
- Signing: shipping widgets means team-signing the main app as well as the extension (macOS 15 guards group containers), which also makes every user answer the Keychain prompt once more after that update.
- Settings › General: "Show note text in widgets" (on; off shows titles only).

## Calls made after the builder check

- No "locked" error: locked sync doesn't block actions.
- A cold launch opens Waymark visibly and leaves it open; actions wait up to 20 s for it to finish opening.
- Changes made by actions reach open windows through a new hook, using the existing reload banner when you're typing.
- Shortcuts never see trashed notes or templates.
- Open Today's Note works before templates ship, with a blank note.
- The small Quick widget is a single tap target.
- Widgets will need the main app team-signed too.

## Left to the builder

Intent parameter summaries' wording, entity query details, snapshot format, widget layout details, tests (intents are tested through their `perform` logic against a temp vault).
