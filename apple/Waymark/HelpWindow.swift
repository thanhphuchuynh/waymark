import SwiftUI

/// Help › Markdown & Shortcuts: a read-only note, styled like any other.
struct HelpWindow: View {
    var body: some View {
        StyledEditor(noteId: "help", initialText: helpText, reload: nil, agentLines: [], fontSize: 14,
                     lineWidth: 600, spellcheck: false, browser: nil)
            .frame(minWidth: 520, minHeight: 480)
    }
}

private let helpText = """
# Markdown & Shortcuts

Notes are plain Markdown. Waymark styles it as you type; the marks stay, faded.

## Text
**Bold** ⌘B · _Italic_ ⌘I · `Code` ⌘E · ~~Strikethrough~~
[A link](https://waymark.app) ⌘K · [[Another note]] links to a note by its title. Type [[ to pick one.

## Headings
# Heading 1 ⌘1
## Heading 2 ⌘2
### Heading 3 ⌘3

## Lists and tasks
- A list item (Tab nests it, Shift-Tab moves it back)
  - A nested item
1. A numbered item
- [ ] A task ⇧⌘L (click the box to tick it)
- [x] A finished task

> A quote

```swift
let code = "in a fenced block"
```

Paste or drop an image to add it; it's stored encrypted with your notes.

## Tables, diagrams and math
| Block | How to write it |
|:--|:--|
| Table | Cells between pipes, with dashes under the header |
| Diagram | A code block named mermaid |
| Formula | Dollar signs around it |

```mermaid
graph LR
  Write --> Save --> Sync
```

A formula stands in the text, like $a^2 + b^2 = c^2$, or on a line of its own between double signs. Click a block to see its source.
- Tab next cell · ↩ new row
- Insert Table ⌥⌘T
- Line Up Columns ⌥⌘L

## Shortcuts
- New note ⌘N · New tab ⌘T · New window ⇧⌘N
- Today's Note ⇧⌘D · New note from a template ⌥⌘1 to ⌥⌘9 (in title order)
- Show or hide the sidebar ⌃⌘S
- Find ⌘F · Find and replace ⌥⌘F

## Templates
Make any note a template from Note › Make Template. A new note made from it fills in:
- `{{title}}` the new note's title
- `{{date}}` the date, as 2026-12-25
- `{{time}}` the time, 24-hour, as 14:05
- `{{cursor}}` where you start typing
"""
