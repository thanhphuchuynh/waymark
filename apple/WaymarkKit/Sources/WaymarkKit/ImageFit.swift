#if os(macOS)
import AppKit
#endif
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

/// A HEIC, TIFF or BMP file as JPEG (the vault takes none of them), at most `maxPixels` on its
/// longest side; nil for anything else, which the core reads itself. The type comes from the
/// content, not the name.
func jpegIfNeeded(_ path: String, maxPixels: Int? = nil) -> Data? {
    CGImageSourceCreateWithURL(URL(filePath: path) as CFURL, nil).flatMap { jpeg($0, maxPixels) }
}

/// The same for image bytes (a paste).
public func jpegIfNeeded(_ data: Data, maxPixels: Int? = nil) -> Data? {
    CGImageSourceCreateWithData(data as CFData, nil).flatMap { jpeg($0, maxPixels) }
}

// ponytail: a multi-page TIFF keeps only its first page.
private func jpeg(_ source: CGImageSource, _ maxPixels: Int?) -> Data? {
    guard let type = CGImageSourceGetType(source).flatMap({ UTType($0 as String) }),
          [UTType.heic, .heif, .tiff, .bmp].contains(where: type.conforms(to:)) else { return nil }
    let out = NSMutableData()
    guard let dest = CGImageDestinationCreateWithData(out, UTType.jpeg.identifier as CFString, 1, nil) else { return nil }
    var options: [CFString: Any] = [kCGImageDestinationLossyCompressionQuality: 0.9]
    options[kCGImageDestinationImageMaxPixelSize] = maxPixels
    // Keeps the orientation and other metadata of the original.
    CGImageDestinationAddImageFromSource(dest, source, 0, options as CFDictionary)
    return CGImageDestinationFinalize(dest) ? out as Data : nil
}

#if os(macOS)
/// A picture of an import that the vault doesn't take, as one that it does: a photo as JPEG, an
/// SVG drawing as PNG. Nil for any other: the core reads it itself, or lists it.
func importedPicture(_ path: String, maxPixels: Int?) -> Data? {
    if let photo = jpegIfNeeded(path, maxPixels: maxPixels) { return photo }
    let url = URL(filePath: path)
    guard url.pathExtension.lowercased() == "svg",
          let size = try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize, size <= 20 << 20 else { return nil }
    return (try? Data(contentsOf: url)).flatMap { png(svg: $0, maxPixels) }
}

func importedPicture(_ data: Data, maxPixels: Int?) -> Data? {
    jpegIfNeeded(data, maxPixels: maxPixels) ?? png(svg: data, maxPixels)
}

/// Twice as many pixels as the drawing's size, so that its lines are sharp.
private func png(svg: Data, _ maxPixels: Int?) -> Data? {
    // AppKit leaves out HTML in a drawing, and puts a red box for a picture in another file: better
    // listed than half a picture.
    let half = #"<foreignObject|<image[^>]*href\s*=\s*["'](?!data:)"#
    guard svg.prefix(4096).range(of: Data("<svg".utf8)) != nil,
          String(decoding: svg, as: UTF8.self).range(of: half, options: .regularExpression) == nil,
          let image = NSImage(data: svg), image.size.width > 0, image.size.height > 0 else { return nil }
    let size = image.size, k = min(2, CGFloat(maxPixels ?? 4096) / max(size.width, size.height))
    guard let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int((size.width * k).rounded(.up)),
                                     pixelsHigh: Int((size.height * k).rounded(.up)), bitsPerSample: 8, samplesPerPixel: 4,
                                     hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)
    else { return nil }
    rep.size = size
    NSGraphicsContext.saveGraphicsState()
    defer { NSGraphicsContext.restoreGraphicsState() }
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    image.draw(in: NSRect(origin: .zero, size: size))
    return rep.representation(using: .png, properties: [:])
}
#endif
