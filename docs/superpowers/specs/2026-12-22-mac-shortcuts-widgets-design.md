# Shortcuts actions and desktop widgets (Mac): design

Status: draft, awaiting approval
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
- No action may run while the vault is locked or open in another app without saying so clearly.

## Constraints

- The Mac app is unsigned (ad-hoc), not sandboxed. **App Intents** (the Shortcuts actions) live in the main app and work unsigned.
- **Widget extensions must be sandboxed**, and to read data from the app they need a shared App Group container, which requires a signing team (Apple Developer account). Not yet confirmed by a test build; to be checked when widgets are planned.
- Only one process may open the vault (`vault.lock`).

## Approaches

For the actions: (1) **App Intents in the main app (picked)**: macOS launches Waymark in the background if needed and the intent runs against the open `Library`; (2) an Intents extension: separate process, would fight the vault lock. Rejected.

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
- Errors shown in Shortcuts: "Waymark is locked. Open Waymark and unlock it first.", "Waymark is open in another app.", "No note called …".
- Actions that change notes run on the main actor through `Library`, so the open window updates at once.

### Widgets (later)

- `WaymarkWidgets` extension (sandboxed, App Group `<team>.app.waymark`), timeline provider reads `widgets.json`; reload requested by the app after it writes the file (`WidgetCenter.reloadAllTimelines`, debounced 30 s).
- Small "Today": today's note title (date), first two lines, edited time; empty state "No note yet · Tap to start". Small "Quick": two links, Quick note (opens the quick capture panel) and Today.
- Medium "Recent": 4 most recent notes with the agent dot; Medium "Status": up to 5 notes with a chosen status (widget configuration: Active, On hold, Completed, Dropped) and the count.
- Links use `waymark://note/<id>`, `waymark://today`, `waymark://capture`, handled by the app.
- Settings › General: "Show note text in widgets" (on; off shows titles only).

## Left to the builder

Intent parameter summaries' wording, entity query details, snapshot format, widget layout details, tests (intents are tested through their `perform` logic against a temp vault).
