import Foundation

/// What points at the open note: notes that link to it, and notes that only say its title.
public struct NoteLinks: Equatable, Sendable {
    public var linked: [Backlink] = []
    public var mentions: [Backlink] = []
    public init(linked: [Backlink] = [], mentions: [Backlink] = []) { self.linked = linked; self.mentions = mentions }
    public var isEmpty: Bool { linked.isEmpty && mentions.isEmpty }
}

/// The core returns at most this many mentions.
public let mentionsMax = 200
/// How many of each are shown before "Show all".
public let linksShown = 20

public func linkedTitle(_ count: Int) -> String { "Linked from \(count) \(count == 1 ? "note" : "notes")" }

public func mentionsTitle(_ count: Int) -> String {
    "Mentioned without a link · \(count)\(count >= mentionsMax ? "+" : "")"
}
