#if os(macOS)
import AppKit
import Testing
@testable import WaymarkKit

private final class Spy: ImageFocusView {
    var previews = 0
    override func previewImage() { previews += 1 }
}

private func key(_ characters: String, _ code: UInt16) -> NSEvent {
    NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: 0, context: nil,
                     characters: characters, charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code)!
}

@MainActor @Test func keysOnAFocusedImageNeverEditTheNote() {
    let body = "![](wm-img://abc)\nhello"
    let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 300, height: 200), styleMask: [.borderless], backing: .buffered, defer: true)
    window.isReleasedWhenClosed = false
    let tv = NSTextView(frame: window.contentLayoutRect)
    window.contentView = tv
    tv.string = body
    tv.setSelectedRange(NSRange(location: 18, length: 5))   // a selection nobody sees while the image has focus
    let image = Spy(frame: NSRect(x: 0, y: 0, width: 100, height: 100))
    image.referenceEnd = 17
    tv.addSubview(image)
    #expect(window.makeFirstResponder(image))

    // Letters, Delete, forward delete, Return, Tab.
    for (c, code) in [("a", 0), ("\u{7f}", 51), ("\u{f728}", 117), ("\r", 36), ("\t", 48)] as [(String, UInt16)] {
        image.keyDown(with: key(c, code))
    }
    _ = window.firstResponder?.tryToPerform(#selector(NSText.delete(_:)), with: nil)   // Edit › Delete
    #expect(tv.string == body)
    #expect(window.firstResponder === image)
    // Paste and Cut stop here too (not run: they'd use the real clipboard).
    #expect(image.responds(to: #selector(NSText.paste(_:))))
    #expect(image.responds(to: #selector(NSText.cut(_:))))
    image.keyDown(with: key(" ", 49))
    #expect(image.previews == 1)

    for (c, code) in [("\u{1b}", 53), ("\u{f700}", 126), ("\u{f701}", 125), ("\u{f702}", 123), ("\u{f703}", 124)] as [(String, UInt16)] {
        window.makeFirstResponder(image)
        tv.setSelectedRange(NSRange(location: 0, length: 0))
        image.keyDown(with: key(c, code))
        #expect(window.firstResponder === tv)
        #expect(tv.selectedRange() == NSRange(location: 17, length: 0))
    }
    #expect(tv.string == body)

    // No reference to go back to (the section under the text): the selection stays.
    image.referenceEnd = nil
    window.makeFirstResponder(image)
    tv.setSelectedRange(NSRange(location: 2, length: 5))
    image.keyDown(with: key("\u{1b}", 53))
    #expect(window.firstResponder === tv)
    #expect(tv.selectedRange() == NSRange(location: 2, length: 5))
}
#endif
