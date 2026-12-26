import CoreGraphics
import Foundation
#if canImport(AppKit)
import AppKit
#else
import UIKit
#endif

#if canImport(AppKit)
public typealias PlatformFont = NSFont
typealias PlatformColor = NSColor
#else
public typealias PlatformFont = UIFont
typealias PlatformColor = UIColor
#endif

/// What one line of a block, or one formula in a line, draws: the value of `wmBlock`.
final class BlockMark {
    enum Part {
        case hidden, plain                                      // nothing but, maybe, `below`
        case row(TableLayout, Int)                              // a row of a grid
        case tableLine(first: Bool, last: Bool, current: Bool)  // a line of an open table
        case fence(Picture)                                     // a closed diagram, all of it on its first line
        case equation(Picture)                                  // a closed `$$` block
        case formula(Renderer.Key, Picture?, failed: Bool)      // `$…$`; no picture: it shows its source
    }
    /// Under the last line of an open block.
    enum Below {
        case hint(NSAttributedString, height: CGFloat), message(NSAttributedString, height: CGFloat), picture(Picture)
        var height: CGFloat {
            switch self {
            case .hint(_, let height), .message(_, let height): height
            case .picture(let picture): picture.size.height
            }
        }
        func shows(_ outcome: Renderer.Outcome) -> Bool {
            switch (self, outcome) {
            case (.message(let words, _), .failed(let message)): words.string == message
            case (.picture(let picture), .drawing(let drawing)): picture.drawing.page === drawing.page
            default: false
            }
        }
    }

    let part: Part, below: Below?
    /// Where a click puts the caret, from the start of the line, or of the formula: one for each column, or just one.
    let carets: [Int]
    let width: CGFloat, dark: Bool, phone: Bool

    @MainActor init(_ part: Part, _ look: BlockLook, below: Below? = nil, carets: [Int] = []) {
        (self.part, self.below, self.carets) = (part, below, carets)
        (width, dark, phone) = (look.width, look.dark, look.scrollsWideTables)
    }

    var isFormula: Bool { if case .formula = part { true } else { false } }
    var isHidden: Bool { if case .hidden = part { true } else { false } }
    var isPlain: Bool { if case .plain = part { true } else { false } }

    static let fenceHeight: CGFloat = 28, inset: CGFloat = 14, gap: CGFloat = 8, radius: CGFloat = 8

    /// How far the text of a line sits below the middle of its room: a taller line gets it all on top.
    static func boxShift(_ font: PlatformFont, _ p: NSParagraphStyle) -> CGFloat {
        max(0, (font.ascender - font.descender) * (p.lineHeightMultiple - 1) / 2).rounded()
    }
}

/// A picture at the size it is shown: never wider than the text or higher than 2,000 points.
struct Picture {
    let drawing: Renderer.Drawing, size: CGSize, baseline: CGFloat

    /// `scale`: 1 for a diagram; a formula goes with the size of the text, and is made for 16 points.
    // ponytail: a picture many times wider than the text shrinks to a stripe. Its source is a click away.
    @MainActor init(_ drawing: Renderer.Drawing, _ look: BlockLook, scale: CGFloat = 1, inset: CGFloat = 0) {
        let k = min(scale, max(20, look.width - max(1, 2 * inset)) / drawing.size.width, 2000 / drawing.size.height)
        (self.drawing, size, baseline) = (drawing, CGSize(width: drawing.size.width * k, height: drawing.size.height * k), drawing.baseline * k)
    }

    /// Into a context whose y goes down.
    func draw(in r: CGRect, _ context: CGContext) {
        let box = drawing.page.getBoxRect(.mediaBox)
        context.saveGState()
        context.translateBy(x: r.minX, y: r.maxY)
        context.scaleBy(x: r.width / box.width, y: -r.height / box.height)
        context.translateBy(x: -box.minX, y: -box.minY)
        context.drawPDFPage(drawing.page)
        context.restoreGState()
    }
}

/// What the lines of a fragment look like, in its own coordinates.
@MainActor private struct Lines {
    let paragraph: NSAttributedString, all: [NSTextLineFragment]
    let left: CGFloat, top: CGFloat, bottom: CGFloat

    init?(_ f: NSTextLayoutFragment) {
        // The note's last paragraph also holds the empty line after its final line break: that isn't the block's.
        all = f.textLineFragments.filter { $0.characterRange.length > 0 }
        guard let p = (f.textElement as? NSTextParagraph)?.attributedString, let first = all.first, let last = all.last else { return nil }
        (paragraph, top, bottom) = (p, first.typographicBounds.minY, last.typographicBounds.maxY)
        left = (f.textLayoutManager?.textContainer?.lineFragmentPadding ?? 5) - f.layoutFragmentFrame.minX
    }

    func baseline(_ line: NSTextLineFragment) -> CGFloat { line.typographicBounds.minY + line.glyphOrigin.y }

    /// Where `mark`, on the characters `r`, draws. Nil: nowhere.
    func frame(_ mark: BlockMark, _ r: NSRange) -> CGRect? {
        switch mark.part {
        case .hidden, .plain: return nil
        case .row(let layout, let row): return CGRect(x: left, y: top, width: min(layout.size.width, mark.width), height: layout.rowHeights[row])
        case .tableLine:
            // The box is centred on the text.
            let font = paragraph.attribute(.font, at: 0, effectiveRange: nil) as? PlatformFont, base = baseline(all[0])
            let above = base - (font?.ascender ?? 0) - top, under = all[0].typographicBounds.maxY - base + (font?.descender ?? 0)
            return CGRect(x: left, y: top + max(0, (above - under) / 2).rounded(), width: mark.width, height: bottom - top)
        case .fence(let picture):
            return CGRect(x: left, y: top, width: mark.width, height: BlockMark.fenceHeight + picture.size.height + 2 * BlockMark.inset)
        case .equation(let picture): return CGRect(x: left, y: top, width: mark.width, height: picture.size.height + 20)
        case .formula(_, let picture, _):
            guard let picture, let line = all.first(where: { NSLocationInRange(r.location, $0.characterRange) }) else { return nil }
            return CGRect(x: line.typographicBounds.minX + line.locationForCharacter(at: r.location).x, y: baseline(line) - picture.baseline,
                          width: picture.size.width, height: picture.size.height)
        }
    }

    func frameBelow(_ mark: BlockMark) -> CGRect? {
        guard let below = mark.below else { return nil }
        if case .picture(let p) = below { return CGRect(x: left + (mark.width - p.size.width) / 2, y: bottom + BlockMark.gap, width: p.size.width, height: p.size.height) }
        let box = frame(mark, NSRange())?.maxY ?? bottom   // the hint goes under the box
        return CGRect(x: left, y: box + (box == bottom ? BlockMark.gap : 6), width: mark.width, height: below.height)
    }
}

/// The marks in a fragment, on which characters, and where they draw.
@MainActor func marks(_ f: NSTextLayoutFragment) -> [(mark: BlockMark, range: NSRange, frame: CGRect)] {
    guard let lines = Lines(f) else { return [] }
    return marks(lines).compactMap { mark, r in lines.frame(mark, r).map { (mark, r, $0) } }
}

@MainActor private func marks(_ lines: Lines) -> [(BlockMark, NSRange)] {
    var out: [(BlockMark, NSRange)] = []
    lines.paragraph.enumerateAttribute(.wmBlock, in: NSRange(location: 0, length: lines.paragraph.length)) { value, r, _ in
        // Letters just typed in a line have no mark yet, and part it: what the line draws is still drawn once.
        if let mark = value as? BlockMark, mark.isFormula || !out.contains(where: { $0.0 === mark }) { out.append((mark, r)) }
    }
    return out
}

/// How far what a fragment draws for its block reaches, from the fragment's own origin. For its
/// `renderingSurfaceBounds`. Nil: it draws nothing.
@MainActor public func blockBounds(_ f: NSTextLayoutFragment) -> CGRect? {
    guard let lines = Lines(f) else { return nil }
    return marks(lines).flatMap { [lines.frame($0, $1), lines.frameBelow($0)] }.compactMap { $0 }.reduce(nil) { $0?.union($1) ?? $1 }
}

/// The table row, diagram or formula block that a fragment draws, for a mark of the app's own behind it.
/// Nil: its line is an ordinary one.
@MainActor public func blockArea(_ f: NSTextLayoutFragment) -> CGRect? {
    guard let lines = Lines(f) else { return nil }
    return marks(lines).first { !$0.0.isFormula }.flatMap { lines.frame($0, $1) }
}

/// What a fragment draws for its line. Call it after `super.draw`, with the same point.
@MainActor public func drawBlock(_ f: NSTextLayoutFragment, at point: CGPoint, in context: CGContext) {
    guard let lines = Lines(f) else { return }
    for (mark, r) in marks(lines) {
        if let below = mark.below, let r = lines.frameBelow(mark)?.offsetBy(dx: point.x, dy: point.y) {
            switch below {
            case .hint(let words, _), .message(let words, _):
                drawing(in: context) { words.draw(with: r, options: .usesLineFragmentOrigin, context: nil) }
            case .picture(let picture): picture.draw(in: r, context)
            }
        }
        guard let r = lines.frame(mark, r)?.offsetBy(dx: point.x, dy: point.y) else { continue }
        switch mark.part {
        case .hidden, .plain: break
        case .row(let layout, let row): layout.draw(row, at: r.origin, in: context, dark: mark.dark, width: r.width)
        case .tableLine(let first, let last, let current): drawBox(r, first, last, current, mark.dark, phone: mark.phone, context)
        case .fence(let picture): drawFence(r, picture, mark, context)
        case .equation(let picture), .formula(_, let picture?, _): picture.draw(in: r.centred(picture.size), context)
        case .formula(_, nil, _): break
        }
    }
}

/// One line of the box behind an open table.
private func drawBox(_ r: CGRect, _ first: Bool, _ last: Bool, _ current: Bool, _ dark: Bool, phone: Bool, _ context: CGContext) {
    // Rounded where the table ends; elsewhere the corners lie outside the line.
    let over = BlockMark.radius * 2
    let box = CGRect(x: r.minX, y: r.minY - (first ? 0 : over), width: r.width, height: r.height + (first ? 0 : over) + (last ? 0 : over))
    context.saveGState()
    context.clip(to: r)
    // Under the line's own text: it is drawn already, on a clear layer of its own.
    context.setBlendMode(.destinationOver)
    context.setFillColor((current ? BlockColor.currentRow : .sourceBox).fill(dark, phone: phone))
    context.addPath(CGPath(roundedRect: box, cornerWidth: BlockMark.radius, cornerHeight: BlockMark.radius, transform: nil))
    context.fillPath()
    context.restoreGState()
}

/// A closed diagram: "mermaid" and "Show source" over the picture. On the Mac both are in a frame.
@MainActor private func drawFence(_ r: CGRect, _ picture: Picture, _ mark: BlockMark, _ context: CGContext) {
    let height = BlockMark.fenceHeight
    if !mark.phone {
        context.saveGState()
        context.addPath(CGPath(roundedRect: r, cornerWidth: BlockMark.radius, cornerHeight: BlockMark.radius, transform: nil))
        context.clip()
        context.setFillColor(BlockColor.header.fill(mark.dark, phone: false))
        context.fill(CGRect(x: r.minX, y: r.minY, width: r.width, height: height))
        context.restoreGState()
        context.setStrokeColor(BlockColor.line.color(mark.dark))
        context.setLineWidth(1)
        context.addPath(CGPath(roundedRect: r.insetBy(dx: 0.5, dy: 0.5), cornerWidth: BlockMark.radius, cornerHeight: BlockMark.radius, transform: nil))
        context.strokePath()
    }
    let font = mark.phone ? PlatformFont.systemFont(ofSize: 13) : .monospacedSystemFont(ofSize: 11, weight: .regular)
    func words(_ s: String, _ color: PlatformColor) -> NSAttributedString { NSAttributedString(string: s, attributes: [.font: font, .foregroundColor: color]) }
    let name = words("mermaid" + (mark.phone ? " · " : ""), .paleLabel), show = words("Show source", .linkText)
    let y = r.minY + ((height - name.size().height) / 2).rounded()
    drawing(in: context) {
        name.draw(at: CGPoint(x: r.minX + (mark.phone ? 0 : 14), y: y))
        show.draw(at: CGPoint(x: mark.phone ? r.minX + name.size().width : r.maxX - 14 - show.size().width, y: y))
    }
    picture.draw(in: CGRect(x: r.minX, y: r.minY + height, width: r.width, height: r.height - height).centred(picture.size), context)
}

private extension CGRect {
    func centred(_ size: CGSize) -> CGRect { CGRect(x: midX - size.width / 2, y: midY - size.height / 2, width: size.width, height: size.height) }
}

/// The colours of the blocks, light and dark, from the mockup.
enum BlockColor {
    case header, line, currentRow, sourceBox

    private func rgb(_ dark: Bool) -> [CGFloat] {
        let rgb = switch self {
        case .header: dark ? 0x303034 : 0xecebe7
        case .line: dark ? 0x38383c : 0xe2e1dd
        case .currentRow: dark ? 0x3a4a66 : 0xdde8fb
        case .sourceBox: dark ? 0x2b2b2f : 0xf4f3f0
        }
        return [16, 8, 0].map { CGFloat(rgb >> $0 & 0xff) / 255 }
    }

    func color(_ dark: Bool) -> CGColor {
        CGColor(colorSpace: CGColorSpace(name: CGColorSpace.sRGB)!, components: rgb(dark) + [1])!
    }

    /// The same colour for an area, where what is under it still shows: the selection is under all lines.
    /// As thin as gives the colour on what the editors have behind the text, the system's background.
    func fill(_ dark: Bool, phone: Bool) -> CGColor {
        let ground: CGFloat = dark ? (phone ? 0 : 30 / 255) : 1, rgb = rgb(dark)
        let alpha = rgb.map { $0 > ground ? ($0 - ground) / (1 - ground) : (ground - $0) / max(ground, 0.001) }.max()!
        return CGColor(colorSpace: CGColorSpace(name: CGColorSpace.sRGB)!, components: rgb.map { ground + ($0 - ground) / alpha } + [alpha])!
    }
}

extension PlatformColor {
    #if canImport(AppKit)
    static var textLabel: NSColor { .labelColor }
    static var paleLabel: NSColor { .secondaryLabelColor }
    static var linkText: NSColor { .linkColor }
    #else
    static var textLabel: UIColor { .label }
    static var paleLabel: UIColor { .secondaryLabel }
    static var linkText: UIColor { .link }
    #endif
}

/// Lets strings draw into `context`, whose y goes down.
func drawing(in context: CGContext, _ body: () -> Void) {
    #if canImport(AppKit)
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: true)
    body()
    NSGraphicsContext.restoreGraphicsState()
    #else
    UIGraphicsPushContext(context)
    body()
    UIGraphicsPopContext()
    #endif
}
