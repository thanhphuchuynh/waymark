import Foundation
import Testing
@testable import WaymarkKit

@Test func syncLineForAServer() {
    let now = Date()
    var s = SyncState(folder: nil, server: "https://notes.example.com", user: "ana", locked: false,
                      lastSync: Int64(now.timeIntervalSince1970 * 1000), error: nil)
    let line = { syncLine(s, folderExists: true, syncing: false, now: now) }
    #expect("\(line().title) · \(line().detail)" == "Synced just now · changes arrive instantly")
    #expect(syncLine(s, folderExists: true, syncing: true, now: now).detail == "notes.example.com")

    // The runtime's status text carries the core's "invalid: " prefix.
    for e in ["signed out of the server", "invalid: signed out of the server"] {
        s.error = e
        #expect(line().title == "Signed out — sign in again")
        #expect(line().action == .details)
        #expect(isSignedOut(s))
    }
    #if os(iOS)
    #expect(line().detail == "Your notes on this iPhone are safe.")
    #else
    #expect(line().detail == "Your notes on this Mac are safe.")
    #endif
    s.error = "can't reach the server: timed out"
    #expect(line().title == "Sync failed")
    #expect(!isSignedOut(s))

    // Restored without its Keychain secret: there's nothing to unlock, only to sign in again.
    s.error = nil; s.locked = true
    #expect(line().title == "Signed out — sign in again")
    #expect(line().action == .details)
    #expect(isSignedOut(s))
}
