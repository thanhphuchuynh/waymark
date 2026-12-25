import AppKit
import SwiftUI
import WaymarkKit

/// Under a note's text: the notes that link to it, then those that only say its title.
struct BacklinksView: View {
    let browser: Browser
    /// Opens the note with this id; true: in a new tab.
    let open: (String, Bool) -> Void
    @State private var allLinked = false
    @State private var allMentions = false

    var body: some View {
        let links = browser.links
        if !links.isEmpty {
            VStack(alignment: .leading, spacing: 10) {
                Divider().padding(.bottom, 8)
                if !links.linked.isEmpty {
                    header(linkedTitle(links.linked.count))
                    if browser.backlinksOpen {
                        VStack(alignment: .leading, spacing: 6) {
                            ForEach(allLinked ? links.linked : Array(links.linked.prefix(linksShown)), id: \.id) { l in
                                card(l, hit: linkInk)
                                    .padding(.horizontal, 12).padding(.vertical, 10)
                                    .background(Color(light: 0xf6f5f2, dark: 0x28282b), in: .rect(cornerRadius: 8))
                            }
                            showAll(links.linked.count, $allLinked)
                        }
                    }
                }
                if !links.mentions.isEmpty {
                    // With nothing above it, this title is the one that folds the section.
                    if links.linked.isEmpty { header(mentionsTitle(links.mentions.count)) }
                    if browser.backlinksOpen {
                        if !links.linked.isEmpty {
                            Text(mentionsTitle(links.mentions.count)).fontWeight(.semibold).foregroundStyle(.secondary)
                                .padding(.top, 10)
                                .accessibilityAddTraits(.isHeader)
                        }
                        VStack(alignment: .leading, spacing: 6) {
                            ForEach(allMentions ? links.mentions : Array(links.mentions.prefix(linksShown)), id: \.id) { l in
                                HStack(spacing: 12) {
                                    card(l, hit: .primary)
                                    Button("Link") { Task { await browser.link(mentionIn: l.id) } }
                                        .accessibilityLabel("Link the mention in \(name(l))")
                                }
                                .padding(.horizontal, 12).padding(.vertical, 10)
                                .overlay {
                                    RoundedRectangle(cornerRadius: 8)
                                        .strokeBorder(Color(light: 0xcfcdc8, dark: 0x4a4a50), style: StrokeStyle(dash: [3, 3]))
                                        .allowsHitTesting(false)
                                }
                            }
                            showAll(links.mentions.count, $allMentions)
                        }
                    }
                }
            }
        }
    }

    private func header(_ title: String) -> some View {
        Button { browser.backlinksOpen.toggle() } label: {
            HStack(spacing: 7) {
                Image(systemName: browser.backlinksOpen ? "chevron.down" : "chevron.right")
                    .font(.caption.weight(.semibold)).foregroundStyle(.tertiary).frame(width: 10)
                Image(systemName: "link").foregroundStyle(.secondary)
                Text(title)
            }
            .fontWeight(.semibold)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title)
        .accessibilityValue(browser.backlinksOpen ? "Expanded" : "Collapsed")
    }

    /// The note's title, where it is, and the line with the link or mention.
    private func card(_ l: Backlink, hit: Color) -> some View {
        let book = notebookName(l.notebookId, in: library.notebooks) ?? "Inbox"
        return Button { open(l.id, NSApp.currentEvent?.modifierFlags.contains(.command) == true) } label: {
            VStack(alignment: .leading, spacing: 3) {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text(name(l)).fontWeight(.semibold)
                    Spacer(minLength: 0)
                    TimelineView(.periodic(from: .now, by: 60)) { c in
                        Text("\(book) · \(noteDate(l.updatedAt, now: c.date))")
                            .font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
                    }
                }
                Text(line(l, hit: hit)).foregroundStyle(.secondary).multilineTextAlignment(.leading)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\(name(l)), \(book), \(l.before + l.hit + l.after)")
    }

    // ponytail: builds every card at once, seconds for a thousand; a lazy list if someone has such a note.
    @ViewBuilder private func showAll(_ count: Int, _ all: Binding<Bool>) -> some View {
        if count > linksShown, !all.wrappedValue {
            Button("Show all \(count)") { all.wrappedValue = true }.buttonStyle(.link).padding(.top, 2)
        }
    }

    private func line(_ l: Backlink, hit: Color) -> AttributedString {
        var h = AttributedString(l.hit)
        h.foregroundColor = hit
        h.backgroundColor = linkInk.opacity(0.12)
        return AttributedString(l.before) + h + AttributedString(l.after)
    }

    private var linkInk: Color { Color(light: 0x2f63d9, dark: 0x8fb4ff) }
    private func name(_ l: Backlink) -> String { l.title.isEmpty ? "Untitled" : l.title }
}

/// The section as the editor's footer. Like a picture in the text, it keeps keys, edit commands
/// and clicks off the note's text.
final class BacklinksFooter: ImageFocusView {
    /// The section's own height, 0 while there is nothing to show.
    private var height: CGFloat = 0 { didSet { superview?.needsLayout = true } }
    override var intrinsicContentSize: NSSize { NSSize(width: NSView.noIntrinsicMetric, height: height) }

    init(browser: Browser, open: @escaping (String, Bool) -> Void) {
        super.init(frame: .zero)
        referenceEnd = nil   // Esc and arrows go back to the text and leave its selection alone
        let host = NSHostingView(rootView: VStack(spacing: 0) { BacklinksView(browser: browser, open: open) }
            .frame(maxWidth: .infinity)
            .fixedSize(horizontal: false, vertical: true)
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { [weak self] in self?.height = $0 }
            .frame(minHeight: 0, maxHeight: .infinity, alignment: .top))
        host.sizingOptions = []   // the text view sets the frame
        host.autoresizingMask = [.width, .height]
        addSubview(host)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.cursorUpdate, .activeInKeyWindow, .inVisibleRect], owner: self))
    }

    required init?(coder: NSCoder) { fatalError() }

    override func accessibilityParent() -> Any? { enclosingScrollView }

    /// Not the text's I-beam.
    override func cursorUpdate(with event: NSEvent) { NSCursor.arrow.set() }

    /// A click here leaves the caret in the text.
    override var acceptsFirstResponder: Bool { false }
    override func mouseDown(with event: NSEvent) {}
    override func rightMouseDown(with event: NSEvent) {}
}
