# Waymark's documents

Everything about Waymark is planned here and in the [issues](https://github.com/thanhphuchuynh/waymark/issues). The [Roadmap](https://github.com/thanhphuchuynh/waymark/issues/20) shows what comes next.

- **[How Waymark is built](architecture.md)**: the parts and how they work together.
- **[Vim keys](vim.md)** in the app for Windows and Linux.
- **[Screens](design/README.md)**: the mockup of every screen. They open in a browser.
- **[The new desktop app](design/rune-app/index.html)**: how one app for the Mac, Windows and Linux will look and move. Approved, not built yet.
  - [Design](superpowers/specs/2026-12-31-rune-app-design.md): why, its parts, how no word is lost, the keys, what goes, and the order.
  - [Plan 1, the ground](superpowers/plans/2026-12-31-rune-app-plan-1-ground.md): ten tasks to a window you can write in every day. Nearly done; a check of Vietnamese typing and VoiceOver on a real Mac is still owed.
  - [Plan 2, a working day](superpowers/plans/2027-01-01-rune-app-plan-2-working-day.md): 23 tasks, none larger than middle, in an order that puts first what keeps one in the old app; a trial without it begins after the fifteenth. Not started.
- **[Shared rules](superpowers/specs/2026-12-22-shared-rules.md)**: what holds for every feature, such as who may see a locked note, shortcuts and the build order.

## How a feature is made

1. An **issue** says what it is for, with a list of its tasks.
2. A **design** says what it does and why, with the screens in `design/`.
3. A **plan** cuts it into tasks, each with its tests.
4. Each task is built, tested and reviewed on a branch. When all are done the branch goes into `main`, and the issue is closed when a release has it.

If a plan finds that a design is wrong, the design is corrected in the same commit.

## What comes next

| Feature | Design | Plan | State |
|---|---|---|---|
| [Daily journal](https://github.com/thanhphuchuynh/waymark/issues/6) | [design](superpowers/specs/2026-12-24-daily-journal-design.md) | [plan](superpowers/plans/2026-12-25-daily-journal-plan.md) | building |
| [Vim mode on the Mac](https://github.com/thanhphuchuynh/waymark/issues/7) | [design](superpowers/specs/2026-12-22-mac-vim-design.md) | [plan](superpowers/plans/2026-12-26-mac-vim-plan.md) | building |
| [PDFs with highlights and notes](https://github.com/thanhphuchuynh/waymark/issues/8) | [design](superpowers/specs/2026-12-24-pdf-highlights-design.md) | [plan](superpowers/plans/2026-12-25-pdf-highlights-plan.md) | building |
| [Properties, table and board views](https://github.com/thanhphuchuynh/waymark/issues/9) | [design](superpowers/specs/2026-12-24-properties-views-design.md) | [properties](superpowers/plans/2026-12-25-properties-plan.md) · [views](superpowers/plans/2026-12-25-views-plan.md) | planned |
| [Whiteboards](https://github.com/thanhphuchuynh/waymark/issues/10) | [design](superpowers/specs/2026-12-24-whiteboards-design.md) | [plan](superpowers/plans/2026-12-26-whiteboards-plan.md) | planned |
| [Web clipper](https://github.com/thanhphuchuynh/waymark/issues/11) | [design](superpowers/specs/2026-12-24-web-clipper-design.md) | [plan](superpowers/plans/2026-12-26-web-clipper-plan.md) | building |
| [Export to PDF and HTML](https://github.com/thanhphuchuynh/waymark/issues/12) | [design](superpowers/specs/2026-12-22-export-pdf-html-design.md) | [plan](superpowers/plans/2026-12-26-export-plan.md) | building |
| [Study mode](https://github.com/thanhphuchuynh/waymark/issues/13) | [design](superpowers/specs/2026-12-22-study-mode-design.md) | [plan](superpowers/plans/2026-12-26-study-mode-plan.md) | building |
| [Readwise and Zotero](https://github.com/thanhphuchuynh/waymark/issues/14) | [design](superpowers/specs/2026-12-24-readwise-zotero-design.md) | [plan](superpowers/plans/2026-12-26-readwise-zotero-plan.md) | planned |
| [Shortcuts actions and widgets](https://github.com/thanhphuchuynh/waymark/issues/15) | [design](superpowers/specs/2026-12-22-mac-shortcuts-widgets-design.md) | [plan](superpowers/plans/2026-12-26-mac-shortcuts-plan.md) | planned |
| [AI assistant](https://github.com/thanhphuchuynh/waymark/issues/16) | [design](superpowers/specs/2026-12-24-ai-assistant-design.md) | [plan](superpowers/plans/2026-12-26-ai-assistant-plan.md) | planned |
| [Break Down](https://github.com/thanhphuchuynh/waymark/issues/17) | [design](superpowers/specs/2026-12-24-break-down-design.md) | [plan](superpowers/plans/2026-12-26-break-down-plan.md) | planned |
| [Fold, highlight, comment and outline in notes](https://github.com/thanhphuchuynh/waymark/issues/21) | [design](superpowers/specs/2026-12-28-note-marks-design.md) | [plan](superpowers/plans/2026-12-28-note-marks-plan.md) | planned |
| [Handwriting](https://github.com/thanhphuchuynh/waymark/issues/18) | [design](superpowers/specs/2026-12-24-handwriting-design.md) | not written yet | designed |

"Building" means that some tasks are done on a branch that isn't in `main` yet.

## What is in Waymark

| Feature | Design | Plan |
|---|---|---|
| The first version: notes, sync, images, agents, export folder | [design](superpowers/specs/2026-12-18-waymark-design.md) | [1 local app](superpowers/plans/2026-12-18-waymark-plan-1-local-app.md) · [2 sync](superpowers/plans/2026-12-18-waymark-plan-2-sync.md) · [3 images](superpowers/plans/2026-12-18-waymark-plan-3-images.md) · [4 agents](superpowers/plans/2026-12-18-waymark-plan-4-mcp.md) · [5 export and release](superpowers/plans/2026-12-18-waymark-plan-5-export-release.md) |
| The Mac app | [design](superpowers/specs/2026-12-20-mac-app-design.md) | [1 shared core](superpowers/plans/2026-12-20-mac-plan-1-shared-core.md) · [2 window](superpowers/plans/2026-12-20-mac-plan-2-app-shell.md) · [3 editor](superpowers/plans/2026-12-21-mac-plan-3-editor.md) · [4 Mac features](superpowers/plans/2026-12-22-mac-plan-4-mac-features.md) |
| Sync server | [design](superpowers/specs/2026-12-22-sync-server-design.md) | [plan](superpowers/plans/2026-12-22-sync-server-plan.md) |
| [iPhone app (first version; more in the issue)](https://github.com/thanhphuchuynh/waymark/issues/19) | [design](superpowers/specs/2026-12-22-ios-app-design.md) | [plan](superpowers/plans/2026-12-23-ios-app-plan.md) |
| Import from Apple Notes | [design](superpowers/specs/2026-12-22-apple-notes-import-design.md) | [plan](superpowers/plans/2026-12-23-apple-notes-import-plan.md) |
| Recordings with transcript, text in images | [design](superpowers/specs/2026-12-22-personal-locked-audio-images-design.md) | [plan](superpowers/plans/2026-12-24-media-text-plan.md) |
| Personal space and locked notes | [design](superpowers/specs/2026-12-22-personal-locked-audio-images-design.md) | [plan](superpowers/plans/2026-12-24-personal-locked-plan.md) |
| Reminders | [design](superpowers/specs/2026-12-22-reminders-design.md) | [plan](superpowers/plans/2026-12-24-reminders-due-dates-plan.md) |
| Due dates | [design](superpowers/specs/2026-12-22-due-dates-design.md) | [plan](superpowers/plans/2026-12-24-reminders-due-dates-plan.md) |
| Backlinks and version history | [design](superpowers/specs/2026-12-22-backlinks-history-design.md) | [plan](superpowers/plans/2026-12-25-backlinks-history-plan.md) |
| Templates and Today's Note | [design](superpowers/specs/2026-12-22-templates-design.md) | [plan](superpowers/plans/2026-12-25-templates-plan.md) |
| Tables, diagrams and math | [design](superpowers/specs/2026-12-22-tables-diagrams-math-design.md) | [plan](superpowers/plans/2026-12-25-tables-diagrams-math-plan.md) |
| Layout and Settings | [design](superpowers/specs/2026-12-19-layout-settings-design.md) | [plan](superpowers/plans/2026-12-25-layout-settings-plan.md) |
| Links that follow a renamed note | [design](superpowers/specs/2026-12-22-rename-links-design.md) | [plan](superpowers/plans/2026-12-25-rename-links-plan.md) |
| Import from Inkdrop and Obsidian | [design](superpowers/specs/2026-12-22-importers-design.md) | [plan](superpowers/plans/2026-12-25-importers-plan.md) |
