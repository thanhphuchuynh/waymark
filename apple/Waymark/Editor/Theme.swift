import AppKit
import SwiftUI
import WaymarkKit

extension NSAttributedString.Key {
    /// `Bool` on a task's "[ ]" / "[x]": the fragment draws a box over it.
    static let wmCheckbox = NSAttributedString.Key("wmCheckbox")
    /// `NSImage` (loaded) or `String` hash (loading) on a vault image reference.
    static let wmImage = NSAttributedString.Key("wmImage")
    /// The `String` hash of a loaded image, next to its `wmImage`.
    static let wmImageHash = NSAttributedString.Key("wmImageHash")
    /// `true` on a line an unreviewed agent edit wrote: tint plus a margin dot.
    /// `AudioCard` (loaded) or `String` hash (loading) on a recording reference.
    static let wmAudio = NSAttributedString.Key("wmAudio")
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

    func attributes(_ run: StyleRun, font current: NSFont) -> [NSAttributedString.Key: Any] {
        var a = style(run.style, font: current)
        if let url = linkURL(for: run) { a[.link] = url }
        return a
    }

    private func style(_ s: MDStyle, font current: NSFont) -> [NSAttributedString.Key: Any] {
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
        case .math:
            return [.font: mono]
        case .quote:
            return [.foregroundColor: NSColor.secondaryLabelColor]
        case .link, .wikiLink:
            return [.foregroundColor: NSColor.linkColor]
        case .checkbox:
            return [.foregroundColor: NSColor.clear, .wmCheckbox: true]
        case .done:
            return [.foregroundColor: NSColor.secondaryLabelColor, .strikethroughStyle: NSUnderlineStyle.single.rawValue]
        case .placeholder:
            // In code the font is already this one: shrunk again it would break the columns.
            return [.font: current.isFixedPitch ? current : NSFont.monospacedSystemFont(ofSize: current.pointSize * 0.9, weight: .regular),
                    .foregroundColor: NSColor(Color(light: 0x2550b8, dark: 0xa9c6ff)),
                    .backgroundColor: NSColor(Color(light: 0xe3ecfc, dark: 0x2f3d55))]
        case .image, .audio:
            return [.foregroundColor: NSColor.tertiaryLabelColor,
                    .font: NSFont.systemFont(ofSize: fontSize * 0.8)]
        }
    }

    nonisolated static func fitted(_ size: NSSize, width: CGFloat) -> NSSize {
        fittedImageSize(size, width: width)
    }
}
