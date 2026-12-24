import AppKit
import SwiftUI
import WaymarkKit

/// One recording card in the editor. It can take focus, and like an image it then keeps every
/// key and edit command off the text.
final class RecordingCardView: ImageFocusView {
    private var host: NSHostingView<RecordingCard>?
    private var content: RecordingCard?

    func show(_ new: RecordingCard) {
        guard new.card != content?.card || new.noteId != content?.noteId else { return }
        content = new
        if let host { host.rootView = new; return }
        let host = NSHostingView(rootView: new)
        host.sizingOptions = []   // the editor sets the frame
        host.frame = bounds
        host.autoresizingMask = [.width, .height]
        addSubview(host)
        self.host = host
    }

    /// Space.
    override func previewImage() {
        guard let content, let player = content.browser?.library.audio else { return }
        Task { await player.toggle(hash: content.card.hash) }
    }
}
