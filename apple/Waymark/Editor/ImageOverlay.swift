import AppKit
import ImageIO
import UniformTypeIdentifiers
import VisionKit
import WaymarkKit

/// Sits over one image in the editor, which the fragment draws: the system's Live Text for
/// selecting (Copy, Look Up, Translate), and a click or Space on the rest of the picture.
final class ImageOverlay: ImageFocusView, ImageAnalysisOverlayViewDelegate {
    let imageHash: String
    private let live = ImageAnalysisOverlayView()
    private weak var browser: Browser?
    private let quickLook: (URL) -> Void

    var analysis: ImageAnalysis? {
        get { live.analysis }
        set { if live.analysis !== newValue { live.analysis = newValue } }
    }

    init(imageHash: String, browser: Browser?, quickLook: @escaping (URL) -> Void) {
        self.imageHash = imageHash
        self.browser = browser
        self.quickLook = quickLook
        super.init(frame: .zero)
        live.delegate = self
        live.preferredInteractionTypes = .textSelection
        live.isSupplementaryInterfaceHidden = true
        live.autoresizingMask = [.width, .height]
        addSubview(live)
        setAccessibilityElement(true)
        setAccessibilityRole(.image)
        setAccessibilityLabel("Image")
    }

    required init?(coder: NSCoder) { fatalError() }

    // MARK: Clicks and keys (`ImageFocusView` keeps them off the text)

    override var selectedImageText: String { live.selectedText }

    /// Selecting text in the picture focuses it, so ⌘C copies that and typing can't reach the note.
    func textSelectionDidChange(_ overlayView: ImageAnalysisOverlayView) {
        guard live.hasActiveTextSelection, (window?.firstResponder as? NSView)?.isDescendant(of: self) != true else { return }
        window?.makeFirstResponder(self)
    }

    /// Text (and a selection being dragged) belongs to Live Text; the rest of the picture to us.
    override func hitTest(_ point: NSPoint) -> NSView? {
        guard let hit = super.hitTest(point) else { return nil }
        return live.hasInteractiveItem(at: live.convert(point, from: superview)) ? hit : self
    }

    override func mouseDown(with event: NSEvent) {
        window?.makeFirstResponder(self)
        if live.hasActiveTextSelection { live.resetSelection() } else { open() }
    }

    override func accessibilityPerformPress() -> Bool { open(); return true }

    // MARK: Menu

    override func menu(for event: NSEvent) -> NSMenu? { addItems(to: NSMenu()) }

    func overlayView(_ overlayView: ImageAnalysisOverlayView, updatedMenuFor menu: NSMenu, for event: NSEvent, at point: CGPoint) -> NSMenu {
        addItems(to: menu)
    }

    /// Space goes up to us, for Quick Look.
    func overlayView(_ overlayView: ImageAnalysisOverlayView, shouldHandleKeyDownEvent event: NSEvent) -> Bool {
        event.charactersIgnoringModifiers != " "
    }

    private func addItems(to menu: NSMenu) -> NSMenu {
        if menu.numberOfItems > 0 { menu.addItem(.separator()) }
        func add(_ title: String, _ action: Selector, key: String = "") {
            let item = menu.addItem(withTitle: title, action: action, keyEquivalent: key)
            item.keyEquivalentModifierMask = []
            item.target = self
        }
        if !live.selectedText.isEmpty { add("Search Waymark", #selector(search)) }
        if !live.text.isEmpty { add("Copy All Text in Image", #selector(copyAll)) }
        add("Open Image", #selector(open), key: " ")
        return menu
    }

    @objc private func open() { browser?.panel = .image(imageHash) }

    @objc private func search() {
        guard let browser else { return }
        browser.selection = .allNotes
        browser.searchText = live.selectedText.split(whereSeparator: \.isNewline).joined(separator: " ")
    }

    @objc private func copyAll() {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(live.text, forType: .string)
    }

    /// Quick Look needs a plain copy on disk: a locked note's image opens in the panel instead.
    override func previewImage() {
        guard browser?.openNotePreviewAllowed == true else { open(); return }
        Task { @MainActor in
            if let d = await browser?.library.image(imageHash), let url = PreviewFile.write(d, hash: imageHash) { quickLook(url) }
        }
    }
}

/// Quick Look and Preview need a file: a decrypted copy in a private temporary folder, removed
/// on quit and at the next launch.
enum PreviewFile {
    private static let dir = FileManager.default.temporaryDirectory.appending(path: "waymark-preview")

    static func write(_ data: Data, hash: String) -> URL? {
        let type = CGImageSourceCreateWithData(data as CFData, nil).flatMap(CGImageSourceGetType).flatMap { UTType($0 as String) }
        let url = dir.appending(path: "\(hash.prefix(8)).\(type?.preferredFilenameExtension ?? "png")")
        do {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
            try data.write(to: url)
        } catch { return nil }
        return url
    }

    static func clear() { try? FileManager.default.removeItem(at: dir) }
}
