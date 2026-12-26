import AppKit
import WaymarkKit

/// Draws what text attributes can't: task boxes, the agent margin dot, tables, diagrams and
/// formulas, and vault images (in the paragraph spacing the theme reserved under the reference).
final class MarkdownFragment: NSTextLayoutFragment {
    private var paragraph: NSAttributedString? { (textElement as? NSTextParagraph)?.attributedString }

    private var imageRect: (NSImage, CGRect)? {
        // The note's last paragraph also holds the empty line after its final newline: skip it.
        guard let p = paragraph, let last = textLineFragments.last(where: { $0.characterRange.length > 0 }) else { return nil }
        var found: NSImage?
        p.enumerateAttribute(.wmImage, in: NSRange(location: 0, length: p.length)) { v, _, stop in
            if let i = v as? NSImage { found = i; stop.pointee = true }
        }
        guard let img = found else { return nil }
        let size = Theme.fitted(img.size, width: max(40, lineWidth - 2 * pad))
        return (img, CGRect(x: left, y: last.typographicBounds.maxY + 4, width: size.width, height: size.height))
    }

    /// Where the image is drawn (the editor puts its Live Text view there).
    var imageFrame: CGRect? { imageRect?.1 }

    /// Where the paragraph's recording card goes (the editor puts a view there): under the text,
    /// like an image, and under the image if there is one.
    var cardFrame: CGRect? {
        guard let last = textLineFragments.last(where: { $0.characterRange.length > 0 }) else { return nil }
        return CGRect(x: left, y: (imageRect?.1.maxY ?? last.typographicBounds.maxY) + 4,
                      width: max(40, lineWidth - 2 * pad), height: AudioCard.height)
    }

    private var hasAgentLine: Bool {
        guard let p = paragraph, p.length > 0 else { return false }
        return p.attribute(.wmAgent, at: 0, effectiveRange: nil) != nil
    }

    override var renderingSurfaceBounds: CGRect {
        var b = super.renderingSurfaceBounds
        if let (_, r) = imageRect { b = b.union(r) }
        if hasAgentLine { b = b.union(CGRect(x: -16, y: 0, width: lineWidth + 16, height: layoutFragmentFrame.height)) }
        nonisolated(unsafe) let me = self   // on the main thread
        if let r = MainActor.assumeIsolated({ blockBounds(me) }) { b = b.union(r) }
        return b
    }

    private var lineWidth: CGFloat { textLayoutManager?.textContainer?.size.width ?? 600 }
    private var pad: CGFloat { textLayoutManager?.textContainer?.lineFragmentPadding ?? 5 }
    /// The text's left edge, where tables and diagrams stand too, from the fragment's own.
    private var left: CGFloat { pad - layoutFragmentFrame.minX }

    /// Where a line's text sits: its baseline, in fragment coordinates.
    private func baseline(_ line: NSTextLineFragment) -> CGFloat { line.typographicBounds.minY + line.glyphOrigin.y }

    override func draw(at point: CGPoint, in context: CGContext) {
        guard let p = paragraph else { super.draw(at: point, in: context); return }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: true)
        defer { NSGraphicsContext.restoreGraphicsState() }
        nonisolated(unsafe) let (me, context) = (self, context)   // on the main thread
        if hasAgentLine, let first = textLineFragments.first, let last = textLineFragments.last {
            // A faint tint across the whole line, under the text, and a dot in the margin.
            let block = MainActor.assumeIsolated { blockArea(me) }
            let area = block ?? CGRect(x: 0, y: first.typographicBounds.minY, width: lineWidth,
                                       height: last.typographicBounds.maxY - first.typographicBounds.minY)
            agentDotColor.withAlphaComponent(0.10).setFill()
            area.offsetBy(dx: point.x, dy: point.y).fill()
            agentDotColor.setFill()
            // Beside the first line of what a block shows: its own text is hidden, or not where the block is.
            let y = block.map { $0.minY + min($0.height, 31) / 2 - 3 } ?? baseline(first) - 7
            NSBezierPath(ovalIn: CGRect(x: point.x - 14, y: point.y + y, width: 6, height: 6)).fill()
        }
        super.draw(at: point, in: context)
        MainActor.assumeIsolated { drawBlock(me, at: point, in: context) }
        p.enumerateAttribute(.wmCheckbox, in: NSRange(location: 0, length: p.length)) { v, r, _ in
            guard v != nil, let line = textLineFragments.first(where: { NSLocationInRange(r.location, $0.characterRange) }) else { return }
            let x0 = line.locationForCharacter(at: r.location).x, x1 = line.locationForCharacter(at: NSMaxRange(r)).x
            let checked = (p.string as NSString).substring(with: r).lowercased() == "[x]"
            let side = min(x1 - x0, line.typographicBounds.height * 0.62)
            let box = CGRect(x: point.x + line.typographicBounds.minX + x0 + (x1 - x0 - side) / 2,
                             y: point.y + baseline(line) - side * 0.85, width: side, height: side)
            let name = checked ? "checkmark.square.fill" : "square"
            // Not the accent: amber is for agent marks only.
            let colors: [NSColor] = checked ? [.white, .secondaryLabelColor] : [.secondaryLabelColor]
            let cfg = NSImage.SymbolConfiguration(pointSize: side, weight: .regular).applying(.init(paletteColors: colors))
            NSImage(systemSymbolName: name, accessibilityDescription: checked ? "Done" : "To do")?
                .withSymbolConfiguration(cfg)?.draw(in: box)
        }
        if let (img, r) = imageRect {
            img.draw(in: r.offsetBy(dx: point.x, dy: point.y), from: .zero, operation: .sourceOver, fraction: 1,
                     respectFlipped: true, hints: nil)
        }
    }

    /// The accent (amber by default), read from settings like `Accent.current`.
    private var agentDotColor: NSColor { NSColor(Accent.current) }
}
