import AppKit
import WaymarkKit

extension NSAttributedString.Key {
    /// `Bool` on a task's "[ ]" / "[x]": the fragment draws a box over it.
    static let wmCheckbox = NSAttributedString.Key("wmCheckbox")
    /// `NSImage` (loaded) or `String` hash (loading) on a vault image reference.
    static let wmImage = NSAttributedString.Key("wmImage")
    /// `true` on a line an unreviewed agent edit wrote: tint plus a margin dot.
    static let wmAgent = NSAttributedString.Key("wmAgent")
}

/// Fonts and colours for the styled editor. Attributes only: the text is never changed.
@MainActor
struct Theme {
    let fontSize: CGFloat

    var body: NSFont { .systemFont(ofSize: fontSize) }
    var mono: NSFont { .monospacedSystemFont(ofSize: fontSize * 0.9, weight: .regular) }

    var paragraph: NSParagraphStyle {
        let p = NSMutableParagraphStyle()
        p.lineHeightMultiple = 1.65
        return p
    }

    var base: [NSAttributedString.Key: Any] {
        [.font: body, .foregroundColor: NSColor.labelColor, .paragraphStyle: paragraph]
    }

    static let headingScale: [CGFloat] = [1.6, 1.4, 1.25, 1.1, 1.0, 1.0]

    func attributes(_ s: MDStyle, font current: NSFont) -> [NSAttributedString.Key: Any] {
        let fm = NSFontManager.shared
        switch s {
        case .heading(let n):
            return [.font: NSFont.systemFont(ofSize: fontSize * Self.headingScale[min(max(n, 1), 6) - 1], weight: .bold)]
        case .mark:
            return [.foregroundColor: NSColor.tertiaryLabelColor]
        case .bold:
            return [.font: fm.convert(current, toHaveTrait: .boldFontMask)]
        case .italic:
            return [.font: fm.convert(current, toHaveTrait: .italicFontMask)]
        case .strike:
            return [.strikethroughStyle: NSUnderlineStyle.single.rawValue]
        case .code:
            return [.font: mono, .backgroundColor: NSColor.quaternarySystemFill]
        case .codeBlock:
            return [.font: mono, .backgroundColor: NSColor.quaternarySystemFill]
        case .quote:
            return [.foregroundColor: NSColor.secondaryLabelColor]
        case .link(let url):
            var a: [NSAttributedString.Key: Any] = [.foregroundColor: NSColor.linkColor]
            if let u = URL(string: url) { a[.link] = u }
            return a
        case .wikiLink(let title):
            let t = title.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? ""
            return [.foregroundColor: NSColor.linkColor, .link: URL(string: "waymark-note:\(t)") as Any]
        case .checkbox:
            return [.foregroundColor: NSColor.clear, .wmCheckbox: true]
        case .done:
            return [.foregroundColor: NSColor.secondaryLabelColor, .strikethroughStyle: NSUnderlineStyle.single.rawValue]
        case .image:
            return [.foregroundColor: NSColor.tertiaryLabelColor,
                    .font: NSFont.systemFont(ofSize: fontSize * 0.8)]
        }
    }

    /// An image's size in the editor: fits the column, never larger than it is, at most 480 pt tall.
    nonisolated static func fitted(_ size: NSSize, width: CGFloat) -> NSSize {
        guard size.width > 0, size.height > 0 else { return .zero }
        let k = min(1, width / size.width, 480 / size.height)
        return NSSize(width: size.width * k, height: size.height * k)
    }
}
