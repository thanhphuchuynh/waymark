#if os(macOS)
import AppKit
import Carbon.HIToolbox

/// A global keyboard shortcut (the quick capture key).
public struct KeyCombo: Codable, Equatable, Sendable {
    public var keyCode: UInt32      // Carbon virtual key code
    public var modifiers: UInt      // NSEvent.ModifierFlags raw value, device-independent bits only

    public init(keyCode: UInt32, modifiers: UInt) {
        self.keyCode = keyCode
        self.modifiers = modifiers & NSEvent.ModifierFlags.deviceIndependentFlagsMask.rawValue
    }

    public static let quickCaptureDefault = KeyCombo(keyCode: UInt32(kVK_Space),
                                                     modifiers: NSEvent.ModifierFlags([.control, .option]).rawValue)

    private var flags: NSEvent.ModifierFlags { NSEvent.ModifierFlags(rawValue: modifiers) }

    /// "⌃⌥Space": modifiers in the Mac's ⌃⌥⇧⌘ order, then the key.
    public var display: String {
        var s = ""
        if flags.contains(.control) { s += "⌃" }
        if flags.contains(.option) { s += "⌥" }
        if flags.contains(.shift) { s += "⇧" }
        if flags.contains(.command) { s += "⌘" }
        return s + (Self.names[Int(keyCode)] ?? "Key \(keyCode)")
    }

    public var carbonModifiers: UInt32 {
        var m = 0
        if flags.contains(.control) { m |= controlKey }
        if flags.contains(.option) { m |= optionKey }
        if flags.contains(.shift) { m |= shiftKey }
        if flags.contains(.command) { m |= cmdKey }
        return UInt32(m)
    }

    public static func load(_ d: UserDefaults) -> KeyCombo {
        d.data(forKey: "quickCaptureKey").flatMap { try? JSONDecoder().decode(KeyCombo.self, from: $0) } ?? .quickCaptureDefault
    }

    public func save(_ d: UserDefaults) {
        d.set(try? JSONEncoder().encode(self), forKey: "quickCaptureKey")
    }

    private static let names: [Int: String] = {
        var n: [Int: String] = [kVK_Space: "Space", kVK_Return: "Return"]
        let letters: [(Int, String)] = [
            (kVK_ANSI_A, "A"), (kVK_ANSI_B, "B"), (kVK_ANSI_C, "C"), (kVK_ANSI_D, "D"), (kVK_ANSI_E, "E"),
            (kVK_ANSI_F, "F"), (kVK_ANSI_G, "G"), (kVK_ANSI_H, "H"), (kVK_ANSI_I, "I"), (kVK_ANSI_J, "J"),
            (kVK_ANSI_K, "K"), (kVK_ANSI_L, "L"), (kVK_ANSI_M, "M"), (kVK_ANSI_N, "N"), (kVK_ANSI_O, "O"),
            (kVK_ANSI_P, "P"), (kVK_ANSI_Q, "Q"), (kVK_ANSI_R, "R"), (kVK_ANSI_S, "S"), (kVK_ANSI_T, "T"),
            (kVK_ANSI_U, "U"), (kVK_ANSI_V, "V"), (kVK_ANSI_W, "W"), (kVK_ANSI_X, "X"), (kVK_ANSI_Y, "Y"),
            (kVK_ANSI_Z, "Z"), (kVK_ANSI_0, "0"), (kVK_ANSI_1, "1"), (kVK_ANSI_2, "2"), (kVK_ANSI_3, "3"),
            (kVK_ANSI_4, "4"), (kVK_ANSI_5, "5"), (kVK_ANSI_6, "6"), (kVK_ANSI_7, "7"), (kVK_ANSI_8, "8"),
            (kVK_ANSI_9, "9"),
        ]
        for (k, v) in letters { n[k] = v }
        return n
    }()
}
#endif
