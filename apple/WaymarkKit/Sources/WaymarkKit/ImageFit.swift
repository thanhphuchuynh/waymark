import CoreGraphics

/// An image's size in the editor: fits the column, never larger than it is, at most 480 pt tall.
public func fittedImageSize(_ size: CGSize, width: CGFloat) -> CGSize {
    guard size.width > 0, size.height > 0 else { return .zero }
    let k = min(1, width / size.width, 480 / size.height)
    return CGSize(width: size.width * k, height: size.height * k)
}
