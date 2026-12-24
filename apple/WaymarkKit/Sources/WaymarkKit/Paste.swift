#if os(macOS)
import AppKit
import UniformTypeIdentifiers

/// Images to store from a paste or drop. Image files come first (Finder also puts their names
/// on the pasteboard as text); otherwise any text means a text paste, even next to image data.
@MainActor
public func pastedImages(_ pb: NSPasteboard) -> [Data] {
    let files = pb.readObjects(forClasses: [NSURL.self], options: [
        .urlReadingFileURLsOnly: true,
        .urlReadingContentsConformToTypes: [UTType.image.identifier],
    ]) as? [URL] ?? []
    if !files.isEmpty { return files.compactMap { try? Data(contentsOf: $0) } }
    guard pb.string(forType: .string) == nil else { return [] }
    return (pb.readObjects(forClasses: [NSImage.self]) as? [NSImage] ?? []).compactMap { img in
        img.tiffRepresentation.flatMap { NSBitmapImageRep(data: $0)?.representation(using: .png, properties: [:]) }
    }
}
#endif
