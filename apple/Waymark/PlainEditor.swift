import AppKit
import SwiftUI

/// A plain-text editor over NSTextView. Mac Plan 3 replaces it with the styled editor.
struct PlainEditor: NSViewRepresentable {
    let text: String
    let reloadToken: Int
    let fontSize: Double
    let lineWidth: CGFloat?
    let spellcheck: Bool
    let onChange: (String) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeNSView(context: Context) -> NSScrollView {
        let scroll = NSTextView.scrollableTextView()
        let tv = scroll.documentView as! NSTextView
        tv.isRichText = false
        tv.allowsUndo = true
        tv.isAutomaticQuoteSubstitutionEnabled = false
        tv.isAutomaticDashSubstitutionEnabled = false
        tv.isAutomaticTextReplacementEnabled = false
        tv.textContainerInset = NSSize(width: 24, height: 8)
        tv.string = text
        tv.delegate = context.coordinator
        context.coordinator.token = reloadToken
        apply(tv, scroll)
        return scroll
    }

    func updateNSView(_ scroll: NSScrollView, context: Context) {
        let tv = scroll.documentView as! NSTextView
        context.coordinator.parent = self
        if context.coordinator.token != reloadToken, tv.string != text {
            // The note changed elsewhere (an agent, sync): show it, keeping the cursor near where it was.
            let sel = tv.selectedRange()
            tv.string = text
            let len = (text as NSString).length
            tv.setSelectedRange(NSRange(location: min(sel.location, len), length: 0))
        }
        context.coordinator.token = reloadToken
        apply(tv, scroll)
    }

    private func apply(_ tv: NSTextView, _ scroll: NSScrollView) {
        tv.font = .systemFont(ofSize: fontSize)
        tv.isContinuousSpellCheckingEnabled = spellcheck
        // Centre a column of at most `lineWidth` points.
        let width = scroll.contentSize.width
        let side = lineWidth.map { max(24, (width - $0) / 2) } ?? 24
        if tv.textContainerInset.width != side { tv.textContainerInset = NSSize(width: side, height: 8) }
    }

    final class Coordinator: NSObject, NSTextViewDelegate {
        var parent: PlainEditor
        var token = 0
        init(_ p: PlainEditor) { parent = p }
        func textDidChange(_ n: Notification) {
            guard let tv = n.object as? NSTextView else { return }
            parent.onChange(tv.string)
        }
    }
}
