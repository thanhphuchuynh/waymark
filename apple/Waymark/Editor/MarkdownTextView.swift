import AppKit
import UniformTypeIdentifiers
import WaymarkKit

/// The editor's text view: images pasted or dropped become vault images; `[[` completes
/// note titles. Everything else is a stock NSTextView (spell check, Find, Writing Tools…).
final class MarkdownTextView: NSTextView {
    /// Stores image bytes and returns the Markdown that shows them.
    var storeImage: ((Data) async -> String?)?

    // MARK: Images

    /// Image data on `pb`, only when it holds no text (pasting text that mentions an image stays text).
    private func images(on pb: NSPasteboard) -> [Data] {
        guard pb.string(forType: .string) == nil else { return [] }
        let files = pb.readObjects(forClasses: [NSURL.self], options: [
            .urlReadingFileURLsOnly: true,
            .urlReadingContentsConformToTypes: [UTType.image.identifier],
        ]) as? [URL] ?? []
        if !files.isEmpty { return files.compactMap { try? Data(contentsOf: $0) } }
        return (pb.readObjects(forClasses: [NSImage.self]) as? [NSImage] ?? []).compactMap { img in
            img.tiffRepresentation.flatMap { NSBitmapImageRep(data: $0)?.representation(using: .png, properties: [:]) }
        }
    }

    private func insertImages(_ data: [Data], at index: Int) {
        guard let storeImage else { return }
        Task { @MainActor in
            var refs: [String] = []
            for d in data { if let r = await storeImage(d) { refs.append(r) } }
            guard !refs.isEmpty else { NSSound.beep(); return }
            let s = string as NSString
            let at = min(index, s.length)
            let lead = at > 0 && s.character(at: at - 1) != 10 ? "\n" : ""
            let text = lead + refs.joined(separator: "\n") + "\n"
            let r = NSRange(location: at, length: 0)
            if shouldChangeText(in: r, replacementString: text) {
                textStorage?.replaceCharacters(in: r, with: text)
                didChangeText()
                setSelectedRange(NSRange(location: at + (text as NSString).length, length: 0))
            }
        }
    }

    override func paste(_ sender: Any?) {
        let data = images(on: .general)
        if data.isEmpty { super.paste(sender) } else { insertImages(data, at: selectedRange().location) }
    }

    override func performDragOperation(_ sender: any NSDraggingInfo) -> Bool {
        let data = images(on: sender.draggingPasteboard)
        guard !data.isEmpty else { return super.performDragOperation(sender) }
        insertImages(data, at: characterIndexForInsertion(at: convert(sender.draggingLocation, from: nil)))
        return true
    }

    // MARK: [[ completion

    override var rangeForUserCompletion: NSRange {
        wikiPrefix(string, cursor: selectedRange().location) ?? super.rangeForUserCompletion
    }

    override func insertCompletion(_ word: String, forPartialWordRange r: NSRange, movement: Int, isFinal: Bool) {
        let wiki = wikiPrefix(string, cursor: NSMaxRange(r)) != nil
        super.insertCompletion(word, forPartialWordRange: r, movement: movement, isFinal: isFinal)
        guard wiki, isFinal, movement != NSCancelTextMovement else { return }
        let at = selectedRange().location, s = string as NSString
        if at + 2 > s.length || s.substring(with: NSRange(location: at, length: 2)) != "]]" { insertText("]]", replacementRange: selectedRange()) }
        else { setSelectedRange(NSRange(location: at + 2, length: 0)) }
    }
}
