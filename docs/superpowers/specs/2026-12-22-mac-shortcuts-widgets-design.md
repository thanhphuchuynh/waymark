# Shortcuts actions and desktop widgets (Mac): design

Status: approved 2026-12-22, corrected 2026-12-26 while planning (`docs/superpowers/plans/2026-12-26-mac-shortcuts-plan.md`; see the last section)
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

- The Mac app is unsigned (ad-hoc), not sandboxed. **App Intents** (the Shortcuts actions) live in the main app. Whether they work unsigned is **not confirmed**: on macOS 27.0.1 the system service that runs them refuses to register our ad-hoc signed builds as running. The plan's first task settles it.
- **Widget extensions must be sandboxed**, and to read data from the app they need a shared App Group container, which requires a signing team (Apple Developer account). Not yet confirmed by a test build; to be checked when widgets are planned.
- Only one process may open the vault (`vault.lock`).

## Approaches

For the actions: (1) **App Intents in the main app (picked)**: if Waymark isn't running, macOS launches it (expected: Dock icon and its window, and it stays open afterwards; the plan's first task checks) and the intent runs against the open `Library`; (2) an Intents extension: separate process, would fight the vault lock. Rejected.

For widget data: (1) **a small snapshot file (picked)**: the app writes `widgets.json` (titles, first two lines, dates, status, agent mark, today's note id) into the App Group container after each library refresh, debounced; the widget only reads it. The widget never touches the vault, so no lock or keys are needed. (2) The widget opens the vault read-only: needs the lock, the keys and the Rust core in the extension. Rejected.

## Design

### Shortcuts actions (App Intents)

- **Add to Waymark**: text (required), title (default: first line), notebook (an entity from the notebook list; default Inbox), tags, template (an entity from the templates list). Returns the new Note. Creates the note as the user's edit, not an agent edit.
- **Append to Note**: note (entity, required), text (required), "on a new line" (default on). Returns the Note. A locked note is refused.
- **Search Waymark**: query (Waymark search syntax), limit (default 10). Returns a list of Notes.
- **Get Note**: note (entity). Returns title, text, tags, status, notebook, dates. A locked note is refused.
- **Open Note**: note (entity). Brings Waymark forward on that note (same path as a Spotlight result).
- **Open Today's Note**: opens or creates today's note (Templates design's rule). Returns the Note.
- `NoteEntity` (id, title, notebook) with a query that searches titles, so pickers in Shortcuts can find notes. `NotebookEntity` likewise.
- App Shortcuts (zero-setup phrases for Spotlight and Siri): "New Waymark note", "Search Waymark", "Open today's Waymark note".
- Actions wait up to 20 s for the notes to finish opening (a cold launch can stop at the Keychain prompt for the sync key, which is visible because the window opens). Errors shown in Shortcuts: "Waymark is still opening. Answer any prompt in Waymark, then try again.", "Waymark's notes are open in another app.", "No note called …", and the others in the plan (quitting, in the Trash, a template, locked, nothing to add, a notebook or template that is gone). Sync being locked doesn't block actions; local notes work.
- Search Waymark, Get Note and the note pickers never include notes in Trash or templates (a Shortcut can send note text anywhere). Locked notes appear with their title only (shared rules §4), also while unlocked.
- Actions that change notes run through `library.run` on the main actor, are on disk before the action returns, then refresh the lists, and tell any window showing that note through `Library.noteReplaced`, which exists. Typing still queued in a window is saved first; the editor takes the change as one undoable reload, or after the typing in it.
- Open Note uses the same path as a Spotlight result (`library.openRequest`).
- Code layout: intent logic lives in WaymarkKit and is tested there against a temp vault; the intent and entity types themselves are thin wrappers in the app target (App Intents metadata is only extracted from the app target). Shortcuts finds the actions through the installed app; the plan includes a hand check with the DMG-installed copy in /Applications.

### Widgets (later)

- `WaymarkWidgets` extension (sandboxed, App Group `<team>.app.waymark`), timeline provider reads `widgets.json`; reload requested by the app after it writes the file (`WidgetCenter.reloadAllTimelines`, debounced 30 s).
- Small "Today": today's note title (date), first two lines, edited time; empty state "No note yet · Tap to start". Small "Quick note": one tap target that opens the quick capture panel (small widgets have a single tap target; no interactive buttons).
- Medium "Recent": 4 most recent notes with the agent dot; Medium "Status": up to 5 notes with a chosen status (widget configuration: Active, On hold, Completed, Dropped) and the count.
- Links use the `waymark://` URL scheme, which PDF highlights brings to the Mac app; the widgets add `note/<id>`, `today` and `capture`.
- Signing: shipping widgets means team-signing the main app as well as the extension (macOS 15 guards group containers), which also makes every user answer the Keychain prompt once more after that update.
- Settings › General: "Show note text in widgets" (on; off shows titles only).

## Calls made after the builder check

- No "locked" error: locked sync doesn't block actions.
- A cold launch opens Waymark visibly and leaves it open; actions wait up to 20 s for it to finish opening.
- Changes made by actions reach open windows as a reload that waits for your typing (the hook exists).
- Shortcuts never see trashed notes or templates.
- The small Quick widget is a single tap target.
- Widgets will need the main app team-signed too.

## Left to the builder

Intent parameter summaries' wording, entity query details, snapshot format, widget layout details, tests (intents are tested through their `perform` logic against a temp vault).

## Calls made while planning (2026-12-26)

The plan has all of them with their cost. The ones that change what a person sees:

- The text is kept exactly as given; the default title is its first line, which stays in the text.
- An empty text, a notebook that is gone and a template that is gone are errors, not an empty note or Inbox.
- No action asks for confirmation: none deletes or replaces. Get Note's description says that later steps can send the text anywhere.
- Actions that read or open need an unlocked Mac; Add and Append don't.
- The note picker ignores accents, `đ` too, and shows 50 notes, the last edited first.
- Builds that aren't the released app get another bundle id and their own notes folder, because Shortcuts can start any registered copy.
