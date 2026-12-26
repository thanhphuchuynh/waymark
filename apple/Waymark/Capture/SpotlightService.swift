import CoreSpotlight
import WaymarkKit

/// Keeps Spotlight current: a sync two seconds after the library last refreshed.
@MainActor
enum SpotlightService {
    private static var sync: SpotlightSync?
    private static var pending: Task<Void, Never>?

    static func start() {
        guard let index = CoreSpotlightIndex(arguments: CommandLine.arguments, environment: ProcessInfo.processInfo.environment)
        else { return }
        sync = SpotlightSync(library: library, index: index)
        library.onRefresh = { syncSoon() }
    }

    static func syncSoon(delay: Double = 2) {
        pending?.cancel()
        pending = Task {
            try? await Task.sleep(for: .seconds(delay))
            guard !Task.isCancelled else { return }
            await sync?.sync()
        }
    }
}
