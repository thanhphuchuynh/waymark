import AVFoundation
import SwiftUI

/// Plays vault recordings, one at a time. One per library.
@MainActor
public final class AudioPlayer: ObservableObject {
    /// The hash of the recording that is sounding now.
    @Published public private(set) var playing: String?
    /// How far `current` has got, 0…1.
    @Published public private(set) var progress = 0.0
    /// Seconds into `current`, for highlighting the word being spoken.
    @Published public private(set) var currentTime: TimeInterval = 0
    /// The recording playing, paused or loading.
    public private(set) var current: String?

    private var player: AVAudioPlayer?
    private var ticker: Task<Void, Never>?
    private let load: (String) async -> Data?

    public init(load: @escaping (String) async -> Data?) { self.load = load }

    /// Seconds; nil for bytes that don't play.
    public nonisolated static func length(of data: Data) -> TimeInterval? { try? AVAudioPlayer(data: data).duration }

    public func toggle(hash: String) async {
        if current == hash {
            guard let player else { return }   // still loading
            if player.isPlaying { pause() } else { play() }
            return
        }
        stop()
        current = hash
        let data = await load(hash)
        guard current == hash, player == nil else { return }   // another one was tapped meanwhile
        guard let data, let p = try? AVAudioPlayer(data: data) else { current = nil; return }
        player = p
        play()
    }

    public func stop() {
        pause()
        player = nil
        current = nil
        progress = 0
        currentTime = 0
    }

    private func pause() {
        ticker?.cancel()
        player?.pause()
        playing = nil
    }

    private func play() {
        #if os(iOS)
        try? AVAudioSession.sharedInstance().setCategory(.playback)   // heard with the silent switch on
        try? AVAudioSession.sharedInstance().setActive(true)
        #endif
        guard let player, player.play() else { return }
        playing = current
        ticker = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(200))
                guard !Task.isCancelled, let self, let p = self.player else { return }
                // A finished player is back at 0: the bar empties by itself.
                self.progress = p.duration > 0 ? p.currentTime / p.duration : 0
                self.currentTime = p.currentTime
                if !p.isPlaying { self.playing = nil; return }
            }
        }
    }
}

/// `m:ss`.
public func recordingTime(_ seconds: TimeInterval) -> String {
    let s = Int(seconds.rounded())
    return "\(s / 60):" + String(format: "%02d", s % 60)
}

/// A recording reference in the editor, once its length is known.
public struct AudioCard: Hashable, Sendable {
    public let hash: String, name: String
    public let length: TimeInterval
    public static let height: CGFloat = 56

    public init(hash: String, name: String, length: TimeInterval) {
        self.hash = hash
        self.name = name.isEmpty ? "Recording" : name
        self.length = length
    }
}

/// The card under a recording reference; the whole card is the Play/Pause button.
public struct AudioCardView: View {
    let card: AudioCard
    @ObservedObject var player: AudioPlayer

    public init(card: AudioCard, player: AudioPlayer) {
        self.card = card
        self.player = player
    }

    public var body: some View {
        let playing = player.playing == card.hash
        Button {
            Task { await player.toggle(hash: card.hash) }
        } label: {
            HStack(spacing: 12) {
                Image(systemName: playing ? "pause.circle.fill" : "play.circle.fill").font(.system(size: 30))
                VStack(alignment: .leading, spacing: 4) {
                    HStack {
                        Text(card.name).lineLimit(1)
                        Spacer(minLength: 8)
                        Text(recordingTime(card.length)).monospacedDigit().foregroundStyle(.secondary)
                    }
                    .font(.callout)
                    ProgressView(value: player.current == card.hash ? min(1, player.progress) : 0)
                }
            }
            .padding(.horizontal, 12)
            .frame(maxWidth: .infinity, minHeight: AudioCard.height, maxHeight: AudioCard.height)
            .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 10))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(playing ? "Pause" : "Play")
        .accessibilityValue("\(card.name), \(recordingTime(card.length))")
    }
}
