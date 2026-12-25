import CoreGraphics
import Foundation
#if canImport(AppKit)
import AppKit
#else
import UIKit
#endif

/// A closed table as a grid: its sizes, and how it is drawn. Rows count as they show: 0 is the header.
public final class TableLayout {
    public let size: CGSize, rowHeights: [CGFloat]
    let columns: [CGFloat]
    private let cells: [[NSAttributedString]]
    private let tops: [CGFloat], phone: Bool
    private static let padding = CGSize(width: 12, height: 7)
    /// The narrowest a column gets: its padding and one wide character.
    private static func narrowest(_ look: BlockLook) -> CGFloat { 2 * padding.width + ceil(look.body.pointSize) }

    /// Over 200 rows, or columns that can't all be seen, a table shows its source.
    static func fits(_ table: Table, _ look: BlockLook) -> Bool {
        guard table.body.count <= 200 else { return false }
        let columns = table.body.reduce(table.header.cells.count) { max($0, $1.cells.count) }
        // ponytail: 100 columns on the iPhone, so that a row of pipes from anywhere can't take seconds to measure.
        return columns <= (look.scrollsWideTables ? 100 : Int(look.width / narrowest(look)))
    }

    @MainActor init(_ table: Table, in text: NSString, look: BlockLook) {
        phone = look.scrollsWideTables
        let rows = [table.header] + table.body, count = rows.reduce(0) { max($0, $1.cells.count) }
        // As in the mockup: a little smaller than the text.
        let body = look.body.withSize(look.body.pointSize * 14 / 15)
        let bold = look.attributes(StyleRun(range: NSRange(), style: .bold), body)[.font] as? PlatformFont ?? body
        cells = rows.enumerated().map { i, row in
            row.cells.enumerated().map { c, range in
                Self.text(text.substring(with: range), font: i == 0 ? bold : body, align: c < table.aligns.count ? table.aligns[c] : .none, look)
            }
        }
        var natural = [CGFloat](repeating: 0, count: count)
        for row in cells { for (c, cell) in row.enumerated() { natural[c] = max(natural[c], ceil(cell.size().width)) } }
        if look.scrollsWideTables { natural = natural.map { min($0, 220) } }
        let columns = Self.fit(natural.map { max($0 + 2 * Self.padding.width, Self.narrowest(look)) }, to: look.width.rounded(.down), shrink: !look.scrollsWideTables)
        self.columns = columns
        let line = ceil(NSAttributedString(string: " ", attributes: [.font: bold]).size().height)
        rowHeights = cells.map { row in
            row.enumerated().reduce(line) { max($0, ceil($1.element.boundingRect(with: CGSize(width: columns[$1.offset] - 2 * Self.padding.width, height: .greatestFiniteMagnitude),
                                                                                options: .usesLineFragmentOrigin, context: nil).height)) } + 2 * Self.padding.height
        }
        var top: CGFloat = 0
        tops = rowHeights.map { height in defer { top += height }; return top }
        size = CGSize(width: columns.reduce(0, +), height: top)
    }

    /// Wide enough for the text: what is left over goes to every column by its width, what is missing
    /// comes from the widest.
    private static func fit(_ natural: [CGFloat], to width: CGFloat, shrink: Bool) -> [CGFloat] {
        let total = natural.reduce(0, +)
        if total > width, !shrink { return natural }
        var out = natural
        if total <= width {
            out = natural.map { ($0 * width / total).rounded(.down) }
        } else {
            var left = width, most = width, columns = CGFloat(natural.count)
            for w in natural.sorted() {
                if w * columns > left { most = (left / columns).rounded(.down); break }
                left -= w
                columns -= 1
            }
            out = natural.map { min($0, most) }
        }
        // The points lost to rounding: the widest column, the last of them, takes them.
        if let last = out.indices.max(by: { out[$0] <= out[$1] }) { out[last] += width - out.reduce(0, +) }
        return out
    }

    /// A cell as it reads: its styles without their marks. A formula stays text, an image is only named.
    @MainActor private static func text(_ source: String, font: PlatformFont, align: Table.Align, _ look: BlockLook) -> NSAttributedString {
        let p = NSMutableParagraphStyle()
        p.alignment = align == .right ? .right : align == .center ? .center : .left
        p.lineSpacing = 3
        let out = NSMutableAttributedString(string: source, attributes: [.font: font, .foregroundColor: PlatformColor.textLabel, .paragraphStyle: p])
        let s = source as NSString, all = NSRange(location: 0, length: s.length)
        var swaps: [(range: NSRange, with: String)] = []
        for run in inlineRuns(source, in: all) {
            switch run.style {
            case .mark: if s.substring(with: run.range) != "$" { swaps.append((run.range, "")) }
            case .image: swaps.append((run.range, "[image]"))
            case .audio: swaps.append((run.range, "[recording]"))
            case .math: break
            default:
                var a = look.attributes(run, out.attribute(.font, at: run.range.location, effectiveRange: nil) as? PlatformFont ?? font)
                a[.link] = nil   // a click opens the source; string drawing would underline it
                out.addAttributes(a, range: run.range)
            }
        }
        var from = all
        while case let r = s.range(of: "\\|", range: from), r.location != NSNotFound {
            if !swaps.contains(where: { NSIntersectionRange($0.range, r).length > 0 }) { swaps.append((r, "|")) }
            from = NSRange(location: NSMaxRange(r), length: s.length - NSMaxRange(r))
        }
        for swap in swaps.sorted(by: { $0.range.location > $1.range.location }) { out.replaceCharacters(in: swap.range, with: swap.with) }
        return out
    }

    var texts: [[String]] { cells.map { $0.map(\.string) } }

    /// The whole grid, into a context whose y goes down.
    public func draw(at point: CGPoint, in context: CGContext, dark: Bool) {
        for row in rowHeights.indices { draw(row, at: CGPoint(x: point.x, y: point.y + tops[row]), in: context, dark: dark) }
    }

    /// One row, with its part of the frame around the grid. `width`: where it is cut off.
    func draw(_ row: Int, at point: CGPoint, in context: CGContext, dark: Bool, width: CGFloat = .infinity) {
        let line = BlockColor.line.color(dark)
        context.saveGState()
        defer { context.restoreGState() }
        context.clip(to: CGRect(x: point.x, y: point.y, width: min(size.width, width), height: rowHeights[row]))
        let frame = CGPath(roundedRect: CGRect(x: point.x, y: point.y - tops[row], width: size.width, height: size.height).insetBy(dx: 0.5, dy: 0.5),
                           cornerWidth: BlockMark.radius, cornerHeight: BlockMark.radius, transform: nil)
        if row == 0 {
            context.setFillColor(BlockColor.header.fill(dark, phone: phone))
            context.addPath(frame)
            context.fillPath()
        }
        drawing(in: context) {
            var x = point.x
            for (c, cell) in cells[row].enumerated() {
                cell.draw(with: CGRect(x: x + Self.padding.width, y: point.y + Self.padding.height, width: columns[c] - 2 * Self.padding.width,
                                       height: rowHeights[row] - 2 * Self.padding.height), options: .usesLineFragmentOrigin, context: nil)
                x += columns[c]
            }
        }
        context.setStrokeColor(line)
        context.setLineWidth(1)
        context.addPath(frame)
        var x = point.x
        for width in columns.dropLast() {
            x += width
            context.move(to: CGPoint(x: x + 0.5, y: point.y))
            context.addLine(to: CGPoint(x: x + 0.5, y: point.y + rowHeights[row]))
        }
        if row > 0 {
            context.move(to: CGPoint(x: point.x, y: point.y + 0.5))
            context.addLine(to: CGPoint(x: point.x + size.width, y: point.y + 0.5))
        }
        context.strokePath()
    }

    /// The cell at a point of the whole grid; nil outside it.
    public func cell(at point: CGPoint) -> (row: Int, column: Int)? {
        guard CGRect(origin: .zero, size: size).contains(point), let row = tops.lastIndex(where: { $0 <= point.y }) else { return nil }
        return (row, column(at: point.x))
    }

    /// The column nearest to `x`.
    func column(at x: CGFloat) -> Int {
        var right: CGFloat = 0
        return columns.firstIndex { right += $0; return x < right } ?? columns.count - 1
    }
}
