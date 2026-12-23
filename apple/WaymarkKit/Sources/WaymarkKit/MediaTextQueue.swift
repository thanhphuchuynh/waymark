import CoreGraphics
import Foundation

/// Gives each image and recording its text, one at a time in the background. Nothing is saved
/// about the queue itself: `backfill` asks the vault what is still missing.
public actor MediaTextQueue {
    private struct Item: Equatable {
        let noteId, hash: String
        let kind: MediaKind
    }

    private weak var library: Library?
    private let recognize: @Sendable (CGImage) async throws -> [TextLine]
    private var transcribe: (@Sendable (Data) async throws -> MediaTextRecord)?
    private var items: [Item] = []
    private var current: Item?
    private var worker: Task<Void, Never>?
    private var paused = false
    private var scanning = false
    private var rescan = false

    public init(library: Library,
                recognize: @escaping @Sendable (CGImage) async throws -> [TextLine] = { try await TextRecognizer.lines(in: $0) }) {
        self.library = library
        self.recognize = recognize
    }

    /// Until this is set, recordings are left for later.
    public func setTranscribe(_ t: @escaping @Sendable (Data) async throws -> MediaTextRecord) { transcribe = t }

    public func enqueue(noteId: String, hash: String, kind: MediaKind) {
        let item = Item(noteId: noteId, hash: hash, kind: kind)
        guard kind == .image || transcribe != nil, item != current, !items.contains(item) else { return }
        items.append(item)
        start()
    }

    /// Queues everything the vault has no text for.
    public func backfill() async {
        // Asked again mid-scan: the scan may have passed the new note, so go round once more.
        guard !scanning else { rescan = true; return }
        scanning = true
        defer { scanning = false }
        repeat {
            rescan = false
            let missing = (try? await library?.run { try $0.missingMediaText() }) ?? []
            for m in missing { enqueue(noteId: m.noteId, hash: m.hash, kind: m.kind) }
        } while rescan
    }

    /// The item under way finishes; the rest wait.
    public func pause() { paused = true }

    public func resume() {
        paused = false
        start()
    }

    /// Waits until nothing is running (for tests).
    func idle() async { await worker?.value }

    private func start() {
        guard worker == nil, !paused, !items.isEmpty else { return }
        worker = Task(priority: .utility) { await work() }
    }

    private func work() async {
        while !paused, !items.isEmpty {
            let item = items.removeFirst()
            current = item
            // A failure (bytes not synced yet, a damaged file) leaves no entry: the next backfill retries.
            try? await process(item)
            current = nil
        }
        worker = nil
    }

    private func process(_ item: Item) async throws {
        let (noteId, hash) = (item.noteId, item.hash)
        // Already there (this device earlier, or another one through sync): don't recompute.
        let bytes = try await library?.run { s in
            try s.mediaText(noteId: noteId, hash: hash) == nil ? try s.media(hash: hash).bytes : nil
        }
        guard let bytes else { return }
        let text: MediaTextRecord
        switch item.kind {
        case .image:
            guard let image = TextRecognizer.decode(bytes) else { return }
            text = .image(lines: try await recognize(image))
        case .audio:
            guard let transcribe else { return }
            text = try await transcribe(bytes)
        }
        try await library?.run { try $0.setMediaText(noteId: noteId, hash: hash, text: text) }
    }
}
