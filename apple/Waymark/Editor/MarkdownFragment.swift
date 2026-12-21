import AppKit

/// Draws what text attributes can't: task boxes, the agent margin dot, and vault images
/// (in the paragraph spacing the theme reserved under the reference).
final class MarkdownFragment: NSTextLayoutFragment {
    private var paragraph: NSAttributedString? { (textElement as? NSTextParagraph)?.attributedString }

    private var imageRect: (NSImage, CGRect)? {
        guard let p = paragraph, let last = textLineFragments.last else { return nil }
        var found: NSImage?
        p.enumerateAttribute(.wmImage, in: NSRange(location: 0, length: p.length)) { v, _, stop in
            if let i = v as? NSImage { found = i; stop.pointee = true }
        }
        guard let img = found else { return nil }
        let width = textLayoutManager?.textContainer?.size.width ?? 600
        let size = Theme.fitted(img.size, width: max(40, width - 2 * (textLayoutManager?.textContainer?.lineFragmentPadding ?? 5)))
        return (img, CGRect(x: 5, y: last.typographicBounds.maxY + 4, width: size.width, height: size.height))
    }

    private var hasAgentLine: Bool {
        guard let p = paragraph, p.length > 0 else { return false }
        return p.attribute(.wmAgent, at: 0, effectiveRange: nil) != nil
    }

    override var renderingSurfaceBounds: CGRect {
        var b = super.renderingSurfaceBounds
        if let (_, r) = imageRect { b = b.union(r) }
        if hasAgentLine { b = b.union(CGRect(x: -16, y: 0, width: 16, height: 16)) }
        return b
    }

    override func draw(at point: CGPoint, in context: CGContext) {
        super.draw(at: point, in: context)
        guard let p = paragraph else { return }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: true)
        defer { NSGraphicsContext.restoreGraphicsState() }
        if hasAgentLine, let first = textLineFragments.first {
            let y = point.y + first.typographicBounds.midY - 3
            (agentDotColor).setFill()
            NSBezierPath(ovalIn: CGRect(x: point.x - 12, y: y, width: 6, height: 6)).fill()
        }
        p.enumerateAttribute(.wmCheckbox, in: NSRange(location: 0, length: p.length)) { v, r, _ in
            guard v != nil, let line = textLineFragments.first(where: { NSLocationInRange(r.location, $0.characterRange) }) else { return }
            let x0 = line.locationForCharacter(at: r.location).x, x1 = line.locationForCharacter(at: NSMaxRange(r)).x
            let checked = (p.string as NSString).substring(with: r).lowercased() == "[x]"
            let side = min(x1 - x0, line.typographicBounds.height * 0.62)
            let box = CGRect(x: point.x + line.typographicBounds.minX + x0 + (x1 - x0 - side) / 2,
                             y: point.y + line.typographicBounds.midY - side / 2, width: side, height: side)
            let name = checked ? "checkmark.square.fill" : "square"
            let color: NSColor = checked ? agentDotColor : .secondaryLabelColor
            let cfg = NSImage.SymbolConfiguration(pointSize: side, weight: .regular).applying(.init(paletteColors: [color]))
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
