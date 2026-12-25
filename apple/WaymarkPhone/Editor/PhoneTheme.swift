import UIKit
import WaymarkKit

extension NSAttributedString.Key {
    /// `Bool` on a task's "[ ]" / "[x]": the fragment draws a box over it.
    static let wmCheckbox = NSAttributedString.Key("wmCheckbox")
    /// `UIImage` (loaded) or `String` hash (loading) on a vault image reference.
    static let wmImage = NSAttributedString.Key("wmImage")
    /// The `String` hash of a loaded image, next to its `wmImage`.
    static let wmImageHash = NSAttributedString.Key("wmImageHash")
    /// `true` on a line an unreviewed agent edit wrote: tint plus a margin dot.
    /// `AudioCard` (loaded) or `String` hash (loading) on a recording reference.
    static let wmAudio = NSAttributedString.Key("wmAudio")
    static let wmAgent = NSAttributedString.Key("wmAgent")
}

/// The Mac `Theme` in UIKit: fonts and colours per Markdown run. Attributes only: the text is never changed.
struct PhoneTheme {
    let fontSize: CGFloat

    var body: UIFont { .systemFont(ofSize: fontSize) }
    var mono: UIFont { .monospacedSystemFont(ofSize: fontSize * 0.9, weight: .regular) }

    var paragraph: NSParagraphStyle {
        let p = NSMutableParagraphStyle()
        p.lineHeightMultiple = 1.65
        return p
    }

    var base: [NSAttributedString.Key: Any] {
        [.font: body, .foregroundColor: UIColor.label, .paragraphStyle: paragraph]
    }

    static let headingScale: [CGFloat] = [1.6, 1.4, 1.25, 1.1, 1.0, 1.0]

    func attributes(_ run: StyleRun, font current: UIFont) -> [NSAttributedString.Key: Any] {
        var a = style(run.style, font: current)
        if let url = linkURL(for: run) { a[.link] = url }
        return a
    }

    private func adding(_ trait: UIFontDescriptor.SymbolicTraits, to f: UIFont) -> UIFont {
        f.fontDescriptor.withSymbolicTraits(f.fontDescriptor.symbolicTraits.union(trait)).map { UIFont(descriptor: $0, size: f.pointSize) } ?? f
    }

    private func style(_ s: MDStyle, font current: UIFont) -> [NSAttributedString.Key: Any] {
        switch s {
        case .heading(let n):
            return [.font: UIFont.systemFont(ofSize: fontSize * Self.headingScale[min(max(n, 1), 6) - 1], weight: .bold)]
        case .mark:
            return [.foregroundColor: UIColor.tertiaryLabel]
        case .bold:
            return [.font: adding(.traitBold, to: current)]
        case .italic:
            return [.font: adding(.traitItalic, to: current)]
        case .strike:
            return [.strikethroughStyle: NSUnderlineStyle.single.rawValue]
        case .code, .codeBlock:
            return [.font: mono, .backgroundColor: UIColor.quaternarySystemFill]
        case .math:
            return [.font: mono]
        case .quote:
            return [.foregroundColor: UIColor.secondaryLabel]
        case .link, .wikiLink:
            return [.foregroundColor: UIColor.link]
        case .checkbox:
            return [.foregroundColor: UIColor.clear, .wmCheckbox: true]
        case .done:
            return [.foregroundColor: UIColor.secondaryLabel, .strikethroughStyle: NSUnderlineStyle.single.rawValue]
        case .placeholder:
            return [:]
        case .image, .audio:
            return [.foregroundColor: UIColor.tertiaryLabel, .font: UIFont.systemFont(ofSize: fontSize * 0.8)]
        }
    }
}
