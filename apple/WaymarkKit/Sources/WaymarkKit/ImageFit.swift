import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

/// An image's size in the editor: fits the column, never larger than it is, at most 480 pt tall.
public func fittedImageSize(_ size: CGSize, width: CGFloat) -> CGSize {
    guard size.width > 0, size.height > 0 else { return .zero }
    let k = min(1, width / size.width, 480 / size.height)
    return CGSize(width: size.width * k, height: size.height * k)
}

/// A HEIC or TIFF file as full-resolution JPEG (the vault takes neither); nil for anything
/// else, which the core reads itself. The type comes from the content, not the name.
func jpegIfNeeded(_ path: String) -> Data? {
    CGImageSourceCreateWithURL(URL(filePath: path) as CFURL, nil).flatMap(jpeg)
}

/// The same for image bytes (a paste).
public func jpegIfNeeded(_ data: Data) -> Data? {
    CGImageSourceCreateWithData(data as CFData, nil).flatMap(jpeg)
}

// ponytail: a multi-page TIFF keeps only its first page.
private func jpeg(_ source: CGImageSource) -> Data? {
    guard let type = CGImageSourceGetType(source).flatMap({ UTType($0 as String) }),
          [UTType.heic, .heif, .tiff].contains(where: type.conforms(to:)) else { return nil }
    let out = NSMutableData()
    guard let dest = CGImageDestinationCreateWithData(out, UTType.jpeg.identifier as CFString, 1, nil) else { return nil }
    // Keeps the orientation and other metadata of the original.
    CGImageDestinationAddImageFromSource(dest, source, 0, [kCGImageDestinationLossyCompressionQuality: 0.9] as CFDictionary)
    return CGImageDestinationFinalize(dest) ? out as Data : nil
}
