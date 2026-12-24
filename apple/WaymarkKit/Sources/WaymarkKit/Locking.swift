import Foundation
import LocalAuthentication
import Security

/// Touch ID / Face ID, behind a protocol so tests never show a prompt.
public protocol BiometricGate: Sendable {
    var available: Bool { get }
    func evaluate(reason: String) async -> Bool
}

public struct SystemBiometricGate: BiometricGate {
    public init() {}
    public var available: Bool { LAContext().canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: nil) }
    public func evaluate(reason: String) async -> Bool {
        (try? await LAContext().evaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, localizedReason: reason)) ?? false
    }
}

/// Answers `result` and counts how often it was asked.
public final class FakeBiometricGate: BiometricGate, @unchecked Sendable {
    public let available: Bool
    private let result: Bool
    private let lock = NSLock()
    private var _calls = 0
    public var calls: Int { lock.withLock { _calls } }

    public init(available: Bool, result: Bool) { (self.available, self.result) = (available, result) }

    public func evaluate(reason: String) async -> Bool {
        lock.withLock { _calls += 1 }
        return result
    }
}

/// Where the Touch ID / Face ID copy of each lock key is kept. Never log what goes through it.
public protocol LockKeychain: Sendable {
    func save(_ key: Data, id: String) throws
    /// Whether there is a key, without reading it.
    func contains(id: String) -> Bool
    func load(id: String) -> Data?
    func delete(id: String)
}

public struct KeychainError: LocalizedError {
    let status: OSStatus
    public var errorDescription: String? { "The key couldn't be saved in the Keychain (\(status))." }
}

/// Generic passwords of service `app.waymark.lock`, this device only.
// ponytail: the biometric check is the app's (LAContext), not an ACL on the item: that needs a
// signed app. Add `SecAccessControl` with `.biometryCurrentSet` once there is a developer account.
public struct SystemLockKeychain: LockKeychain {
    public init() {}

    private func query(_ id: String) -> [CFString: Any] {
        [kSecClass: kSecClassGenericPassword, kSecAttrService: "app.waymark.lock", kSecAttrAccount: id]
    }

    public func save(_ key: Data, id: String) throws {
        delete(id: id)
        var item = query(id)
        item[kSecValueData] = key
        item[kSecAttrAccessible] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        let status = SecItemAdd(item as CFDictionary, nil)
        guard status == errSecSuccess else { throw KeychainError(status: status) }
    }

    public func contains(id: String) -> Bool { SecItemCopyMatching(query(id) as CFDictionary, nil) == errSecSuccess }

    public func load(id: String) -> Data? {
        var item = query(id)
        item[kSecReturnData] = true
        var out: CFTypeRef?
        return SecItemCopyMatching(item as CFDictionary, &out) == errSecSuccess ? out as? Data : nil
    }

    public func delete(id: String) { SecItemDelete(query(id) as CFDictionary) }
}

/// For tests, and libraries opened with the Keychain off.
public final class MemoryLockKeychain: LockKeychain, @unchecked Sendable {
    private let lock = NSLock()
    private var keys: [String: Data] = [:]
    public init() {}
    public func save(_ key: Data, id: String) throws { lock.withLock { keys[id] = key } }
    public func contains(id: String) -> Bool { lock.withLock { keys[id] != nil } }
    public func load(id: String) -> Data? { lock.withLock { keys[id] } }
    public func delete(id: String) { lock.withLock { keys[id] = nil } }
}

/// Quick Look, Open in Preview and drag-out write plain copies: not for locked notes.
public func previewAllowed(_ meta: NoteMeta) -> Bool { !meta.locked }

public func outdatedDevicesMessage(_ names: [String]) -> String {
    "Update Waymark on \(names.formatted(.list(type: .and))) before locking notes"
}

// MARK: Locked notes and Personal

extension Library {
    /// Makes the vault's lock. Returns a new recovery key to show once, unless the sync
    /// vault's was given. Nothing after the set-up throws: that would lose the key.
    public func setUpLock(password: String, hint: String?, vaultRecoveryKey: String?) async throws -> String? {
        let recovery = try await runNetwork { try $0.setUpLock(password: password, hint: hint, vaultRecoveryKey: vaultRecoveryKey) }
        await refresh()
        await saveKeys()
        return recovery
    }

    public func unlock(password: String) async throws {
        try await run { try $0.unlock(password: password) }
        await refresh()
        await saveKeys()
        await recoverLockedRecordings()
    }

    public func unlock(recoveryKey: String) async throws {
        try await run { try $0.unlockRecovery(key: recoveryKey) }
        await refresh()
        await saveKeys()
        await recoverLockedRecordings()
    }

    /// Touch ID / Face ID. False, without a prompt, when it is off, missing or nothing is saved.
    /// Asked again while its prompt shows (two windows), it gives that prompt's answer.
    public func unlockWithBiometrics() async -> Bool {
        if let asking = biometricUnlock { return await asking.value }
        let t = Task { await biometricUnlockOnce() }
        biometricUnlock = t
        defer { biometricUnlock = nil }
        return await t.value
    }

    private func biometricUnlockOnce() async -> Bool {
        guard useTouchID, biometrics.available else { return false }
        let saved = lock.keys.map(\.keyId).filter { lockKeychain.contains(id: $0) }   // read only once allowed
        guard !saved.isEmpty, await biometrics.evaluate(reason: "open your locked notes") else { return false }
        var opened = false
        for id in saved {
            guard let key = lockKeychain.load(id: id) else { continue }
            do {
                try await run { try $0.unlockWithKey(keyId: id, key: key) }
                opened = true
            } catch WaymarkError.Invalid {
                lockKeychain.delete(id: id)   // stale: the password is asked for instead
            } catch {
                report(error)
            }
        }
        await refresh()
        if opened { await recoverLockedRecordings() }
        return opened
    }

    func saveKeys() async {
        guard useTouchID else { return }
        for k in lock.keys {
            guard let key = try? await run({ $0.lockKeyBytes(keyId: k.keyId) }) else { continue }
            do { try lockKeychain.save(key, id: k.keyId) } catch { report(error) }
        }
    }

    public func lockNow() async {
        await drain()   // typing still queued is saved sealed, while the keys are here
        do { try await run { try $0.lockNow() } } catch { report(error) }
        await refresh()
        await drain()   // the windows have dropped the locked text
    }

    /// A recording of the note is stopped and saved first, so it is sealed with it.
    public func lockNote(_ id: String) async throws {
        locking.insert(id)   // no new recording while the lock is on its way
        defer { locking.remove(id) }
        try await recorder.finish(in: id)
        await drain()
        _ = try await runNetwork { try $0.lockNote(id: id) }
        await refresh()
        await noteReplaced(id)
    }

    public func removeLock(_ id: String) async throws {
        await drain()
        _ = try await run { try $0.removeLock(id: id) }
        await refresh()
        await noteReplaced(id)
    }

    public func changeLockPassword(old: String, new: String) async throws {
        try await run { try $0.changeLockPassword(old: old, new: new) }
        await refresh()
    }

    /// Two lock passwords (set up on two devices) become the older one.
    public func mergeLockKeys() async throws {
        guard lock.keys.count > 1 else { return }
        let (keep, gone) = (lock.keys[0].keyId, lock.keys[1].keyId)
        await drain()
        _ = try await run { try $0.mergeLockKeys(keep: keep, gone: gone) }
        lockKeychain.delete(id: gone)
        await refresh()
        await saveKeys()
    }

    /// What keeps the lock from being set up, to show: other syncing devices too old for
    /// locked notes, or why they can't be checked (fails closed). Nil when nothing does.
    public func lockSetUpProblem() async -> String? {
        do {
            let names = try await runNetwork { try $0.lockBlockers() }
            return names.isEmpty ? nil : outdatedDevicesMessage(names)
        } catch { return describe(error) }
    }

    /// Before quitting: saves now, then says what still couldn't be saved, if anything.
    public func unsavedBeforeQuit() async -> String? {
        await drain()
        _ = try? await run { $0.saveNow() }
        await refresh()
        return saveError
    }

    public func setNotebookPersonal(_ id: String, _ on: Bool) async { await act { try $0.setNotebookPersonal(id: id, personal: on) } }
    public func setAgentsSeePersonal(_ on: Bool) async { await act { try $0.setAgentsSeePersonal(on: on) } }

    /// Whether a window's open locked note refers to this recording.
    func inLockedNote(_ hash: String) -> Bool {
        openNotes.contains { $0.meta.locked && $0.body.contains(hash) }
    }
}
