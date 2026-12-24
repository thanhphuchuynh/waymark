import CoreGraphics
import Foundation
import ImageIO
import Vision

/// Text in pictures, recognised on the device.
public enum TextRecognizer {
    /// The lines in `image`, their boxes normalised to 0–1 with a top-left origin.
    public static func lines(in image: CGImage) async throws -> [TextLine] {
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .accurate
        request.automaticallyDetectsLanguage = true
        try VNImageRequestHandler(cgImage: image).perform([request])
        return (request.results ?? []).compactMap { o in
            guard let text = o.topCandidates(1).first?.string else { return nil }
            let b = o.boundingBox  // Vision's origin is bottom-left
            return TextLine(text: text, x: Float(b.minX), y: Float(1 - b.maxY), w: Float(b.width), h: Float(b.height))
        }
    }

    /// An image file's pixels, turned the way it is shown, so the boxes match what's on screen.
    static func decode(_ data: Data) -> CGImage? {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
        return CGImageSourceCreateThumbnailAtIndex(source, 0, [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
        ] as CFDictionary)
    }
}
