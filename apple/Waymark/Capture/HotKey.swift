import Carbon.HIToolbox
import WaymarkKit

/// One global shortcut through Carbon's RegisterEventHotKey: works from any app and needs no
/// Accessibility permission.
@MainActor
final class HotKey {
    static let shared = HotKey()
    private var ref: EventHotKeyRef?
    private var current: KeyCombo?
    private var nextId: UInt32 = 1
    fileprivate var action: (@MainActor () -> Void)?

    private init() {
        var spec = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        InstallEventHandler(GetApplicationEventTarget(), { _, _, _ in
            Task { @MainActor in HotKey.shared.action?() }
            return noErr
        }, 1, &spec, nil, nil)
    }

    /// Registers `k`, replacing the previous shortcut. False when the system refuses it (another
    /// app holds it); the previous shortcut then stays.
    func register(_ k: KeyCombo, action: @escaping @MainActor () -> Void) -> Bool {
        if k == current { self.action = action; return true }
        var newRef: EventHotKeyRef?
        let id = EventHotKeyID(signature: OSType(0x574D_524B), id: nextId)   // "WMRK"
        nextId += 1
        guard RegisterEventHotKey(k.keyCode, k.carbonModifiers, id, GetApplicationEventTarget(), 0, &newRef) == noErr,
              let newRef else { return false }
        if let ref { UnregisterEventHotKey(ref) }
        ref = newRef; current = k; self.action = action
        return true
    }
}
