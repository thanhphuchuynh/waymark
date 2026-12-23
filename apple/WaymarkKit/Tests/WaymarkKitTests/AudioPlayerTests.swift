import Foundation
import Testing
@testable import WaymarkKit

/// Silence as a 16-bit mono WAV.
func wav(seconds: Double) -> Data {
    let rate: UInt32 = 8000, bytes = UInt32(Double(rate) * seconds) * 2
    func le<T: FixedWidthInteger>(_ v: T) -> Data { withUnsafeBytes(of: v.littleEndian) { Data($0) } }
    var d = Data("RIFF".utf8) + le(36 + bytes) + Data("WAVEfmt ".utf8)
    d += le(UInt32(16)) + le(UInt16(1)) + le(UInt16(1)) + le(rate) + le(rate * 2) + le(UInt16(2)) + le(UInt16(16))
    return d + Data("data".utf8) + le(bytes) + Data(count: Int(bytes))
}

@MainActor @Test func playerTogglesAndReportsDuration() async throws {
    let data = wav(seconds: 1.5)
    #expect(abs(try #require(AudioPlayer.length(of: data)) - 1.5) < 0.01)
    #expect(AudioPlayer.length(of: Data("nope".utf8)) == nil)
    #expect(recordingTime(65.4) == "1:05")

    let player = AudioPlayer { _ in data }
    await player.toggle(hash: "a")
    #expect(player.playing == "a")
    await player.toggle(hash: "a")
    #expect(player.playing == nil)
    #expect(player.current == "a")          // paused, not forgotten
    await player.toggle(hash: "b")          // one recording at a time
    #expect(player.playing == "b" && player.current == "b")
    player.stop()
    #expect(player.playing == nil && player.current == nil)
}
