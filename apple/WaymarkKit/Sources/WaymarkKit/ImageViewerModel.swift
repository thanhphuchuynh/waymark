import CoreGraphics
import Foundation
import Observation

/// What a window's right panel shows, one at a time.
public enum SidePanel: Equatable, Sendable {
    case image(String)      // hash
    case recording(String)  // hash
}

/// The image viewer: the picture and the text recognised in it (Mac and iPhone).
@Observable @MainActor
public final class ImageViewerModel {
    public let noteId: String
    public let hash: String
    public private(set) var data: Data?
    /// `data` decoded, once: the views redraw on every hover and pinch.
    public private(set) var image: CGImage?
    /// Nil until recognition has run for this image.
    public private(set) var lines: [TextLine]?
    @ObservationIgnored private let library: Library

    public init(library: Library, noteId: String, hash: String) {
        self.library = library
        self.noteId = noteId
        self.hash = hash
    }

    /// What "Copy Text" copies.
    public var copyText: String { (lines ?? []).map(\.text).joined(separator: "\n") }

    /// Reads the image and its text; an image nobody has read yet is recognised now.
    public func load() async {
        if data == nil {
            data = await library.image(hash)
            image = data.flatMap(TextRecognizer.decode)
        }
        await read()
        if lines == nil {
            await library.mediaText.enqueue(noteId: noteId, hash: hash, kind: .image)
            await library.mediaText.idle()
            await read()
        }
    }

    private func read() async {
        let (noteId, hash) = (noteId, hash)
        if case .image(let found) = try? await library.run({ try $0.mediaText(noteId: noteId, hash: hash) }) { lines = found }
    }
}

/// Where `body` shows the image (the whole `![…](wm-img://hash)`), UTF-16.
public func imageRange(_ hash: String, in body: String) -> NSRange? {
    markdownRuns(body, in: NSRange(location: 0, length: (body as NSString).length))
        .first { $0.style == .image(hash: hash) }?.range
}

/// Where `body` shows the recording (the whole `![…](wm-audio://hash)`), UTF-16.
public func audioRange(_ hash: String, in body: String) -> NSRange? {
    markdownRuns(body, in: NSRange(location: 0, length: (body as NSString).length))
        .first { if case .audio(hash, _) = $0.style { true } else { false } }?.range
}

/// The image's alt text; nil when it has none.
public func imageAlt(_ hash: String, in body: String) -> String? {
    guard let r = imageRange(hash, in: body) else { return nil }
    let ref = (body as NSString).substring(with: r)
    guard let end = ref.range(of: "](", options: .backwards) else { return nil }
    let alt = ref[ref.index(ref.startIndex, offsetBy: 2)..<end.lowerBound]
    return alt.isEmpty ? nil : String(alt)
}

/// "Insert into Note": `text` as its own paragraph under the line that shows the image.
public func textInsertion(_ text: String, afterImage hash: String, in body: String) -> TextCommand? {
    imageRange(hash, in: body).flatMap { textInsertion(text, after: $0, in: body) }
}

/// `text` as its own paragraph under the line holding `reference`.
public func textInsertion(_ text: String, after reference: NSRange, in body: String) -> TextCommand? {
    guard !text.isEmpty else { return nil }
    let s = body as NSString
    var end = 0, contentsEnd = 0
    s.getLineStart(nil, end: &end, contentsEnd: &contentsEnd, for: reference)
    // A line right below would join the inserted paragraph.
    let joins = end < s.length && s.character(at: end) != 10 && s.character(at: end) != 13
    let insert = "\n\n" + text + (joins ? "\n" : "")
    return TextCommand(NSRange(location: contentsEnd, length: 0), insert,
                       NSRange(location: contentsEnd + 2 + (text as NSString).length, length: 0))
}

extension FoundIn {
    /// The label under a search result that matched only inside an image or recording.
    public var label: String { self == .image ? "Found in image" : "Found in recording" }
}
