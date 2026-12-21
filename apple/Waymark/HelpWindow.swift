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

## Shortcuts
- New note ⌘N · New tab ⌘T · New window ⇧⌘N
- Show or hide the sidebar ⌃⌘S
- Find ⌘F · Find and replace ⌥⌘F
"""
