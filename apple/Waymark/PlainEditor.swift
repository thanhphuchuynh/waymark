import AppKit
import SwiftUI
import WaymarkKit

/// A plain-text editor over NSTextView. Mac Plan 3 replaces it with the styled editor.
struct PlainEditor: NSViewRepresentable {
    let noteId: String
    let initialText: String
    let reload: Browser.Reload?
    let fontSize: Double
    let lineWidth: CGFloat?
    let spellcheck: Bool
    let browser: Browser

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeNSView(context: Context) -> NSScrollView {
        let scroll = NSTextView.scrollableTextView()
        let tv = scroll.documentView as! NSTextView
        tv.isRichText = false
        tv.allowsUndo = true
        tv.isAutomaticQuoteSubstitutionEnabled = false
        tv.isAutomaticDashSubstitutionEnabled = false
        tv.isAutomaticTextReplacementEnabled = false
        tv.string = initialText
        tv.delegate = context.coordinator
        apply(tv, scroll)
        return scroll
    }

    func updateNSView(_ scroll: NSScrollView, context: Context) {
        let tv = scroll.documentView as! NSTextView
        context.coordinator.parent = self
        apply(tv, scroll)
        if let r = reload, r.id == noteId, context.coordinator.handled != r {
            context.coordinator.handled = r
            // Outside the view update: taking the reload changes the browser's state.
            DispatchQueue.main.async { context.coordinator.take(r, in: tv) }
        }
    }

    private func apply(_ tv: NSTextView, _ scroll: NSScrollView) {
        if tv.font?.pointSize != CGFloat(fontSize) { tv.font = .systemFont(ofSize: fontSize) }
        if tv.isContinuousSpellCheckingEnabled != spellcheck { tv.isContinuousSpellCheckingEnabled = spellcheck }
        // Centre a column of at most `lineWidth` points.
        let side = lineWidth.map { max(24, (scroll.contentSize.width - $0) / 2) } ?? 24
        if tv.textContainerInset.width != side { tv.textContainerInset = NSSize(width: side, height: 8) }
    }

    @MainActor final class Coordinator: NSObject, NSTextViewDelegate {
        var parent: PlainEditor
        var handled: Browser.Reload?
        init(_ p: PlainEditor) { parent = p }

        func textDidChange(_ n: Notification) {
            guard let tv = n.object as? NSTextView, !tv.hasMarkedText() else { return }
            parent.browser.type(text: tv.string, in: parent.noteId)
        }

        /// Shows text changed elsewhere, as one undoable replacement that keeps the cursor —
        /// unless something was typed since the reload was offered.
        func take(_ r: Browser.Reload, in tv: NSTextView) {
            guard tv.string == r.from, parent.browser.acceptReload(r) else {
                parent.browser.declineReload(r)
                return
            }
            guard let e = singleEdit(from: r.from, to: r.text) else { return }
            let range = NSRange(location: Int(e.from), length: Int(e.to - e.from))
            if tv.shouldChangeText(in: range, replacementString: e.insert) {
                tv.textStorage?.replaceCharacters(in: range, with: e.insert)
                tv.didChangeText()  // sends the same text back: no edit
            }
        }
    }
}
