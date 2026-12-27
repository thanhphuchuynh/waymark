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

/// HEIC, TIFF or BMP bytes as JPEG (the vault takes none of them); nil for anything else, which the core
/// takes or refuses itself, and for a file cut short. The type comes from the content, not the name.
/// At full size, but for one over the vault's 20 MB: better smaller than missing.
// ponytail: a multi-page TIFF keeps only its first page.
public func jpegIfNeeded(_ data: Data) -> Data? {
    guard let source = CGImageSourceCreateWithData(data as CFData, nil),
          let type = CGImageSourceGetType(source).flatMap({ UTType($0 as String) }),
          [UTType.heic, .heif, .tiff, .bmp].contains(where: type.conforms(to:)), !isCutShort(data) else { return nil }
    let full = jpeg(source)
    return full.map { $0.count > 20 << 20 } == true ? jpeg(source, maxPixels: 4096) : full
}

private func jpeg(_ source: CGImageSource, maxPixels: Int? = nil) -> Data? {
    let out = NSMutableData()
    guard let dest = CGImageDestinationCreateWithData(out, UTType.jpeg.identifier as CFString, 1, nil) else { return nil }
    var options: [CFString: Any] = [kCGImageDestinationLossyCompressionQuality: 0.9]
    options[kCGImageDestinationImageMaxPixelSize] = maxPixels
    // Keeps the orientation and other metadata of the original.
    CGImageDestinationAddImageFromSource(dest, source, 0, options as CFDictionary)
    return CGImageDestinationFinalize(dest) ? out as Data : nil
}

/// Of a HEIC or BMP that lost its end, ImageIO makes a picture that is black there, and says it went well.
/// (It refuses such a TIFF.)
private func isCutShort(_ data: Data) -> Bool {
    func number(_ bytes: some Collection<UInt8>) -> Int { bytes.reduce(0) { $0 << 8 | Int($1) } }
    if data.starts(with: Data("BM".utf8)) { return number(data.dropFirst(2).prefix(4).reversed()) > data.count }
    // A HEIC is a row of boxes, each with its size and its type; the picture is in the one called mdat.
    // What some cameras add behind them is no box.
    var rest = data[...]
    while rest.count >= 8 {
        let short = number(rest.prefix(4)), size = short == 1 ? number(rest.dropFirst(8).prefix(8)) : short
        guard size >= 8 else { return false }   // 0: up to the end
        if size > rest.count { return rest.dropFirst(4).starts(with: Data("mdat".utf8)) }
        rest = rest.dropFirst(size)
    }
    return false
}

#if os(macOS)
/// An SVG that comes out whole as a PNG. Nothing is loaded for one, so a picture in another file would only
/// be missing: better listed.
func isDrawing(_ data: Data) -> Bool {
    guard data.prefix(4096).range(of: Data("<svg".utf8)) != nil, data.count <= 20 << 20 else { return false }
    let another = #"<image[^<>]*href\s*=\s*["'](?!data:)"#
    return String(decoding: data, as: UTF8.self).range(of: another, options: .regularExpression) == nil
}
#endif
