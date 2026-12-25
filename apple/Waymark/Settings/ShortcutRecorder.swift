import AppKit
import Carbon.HIToolbox
import SwiftUI
import WaymarkKit

/// Click, then press the new shortcut (it needs ⌃, ⌥ or ⌘). Esc cancels.
struct ShortcutRecorder: View {
    let combo: KeyCombo
    let onChange: (KeyCombo) -> Void
    @State private var recording = false
    @State private var monitor: Any?

    var body: some View {
        Button(recording ? "Press keys…" : combo.display) { recording ? stop() : start() }
            .monospacedDigit()
            .onDisappear { stop() }
    }

    private func start() {
        recording = true
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { e in
            if e.keyCode == UInt16(kVK_Escape) { stop(); return nil }
            let mods = e.modifierFlags.intersection([.control, .option, .shift, .command])
            guard !mods.intersection([.control, .option, .command]).isEmpty else { NSSound.beep(); return nil }
            stop()
            onChange(KeyCombo(keyCode: UInt32(e.keyCode), modifiers: mods.rawValue))
            return nil
        }
    }

    private func stop() {
        recording = false
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
    }
}
