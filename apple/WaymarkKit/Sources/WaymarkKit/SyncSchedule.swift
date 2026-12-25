/// When the iPhone saves and syncs: what to do as the app opens, comes back, goes to the
/// background, or is woken for a background refresh. The app performs the actions in order.
public struct SyncSchedule: Sendable {
    public enum Phase: Sendable { case launch, foreground, background, refresh }
    public enum Action: Equatable, Sendable { case saveNow, syncNow, eventsOn, eventsOff, startTicking, stopTicking, scheduleRefresh }

    private var inForeground = false

    public init() {}

    public mutating func phase(_ p: Phase) -> [Action] {
        switch p {
        case .launch, .foreground:
            // The scene turns active as the app launches: one round, not two.
            if inForeground { return [] }
            inForeground = true
            return [.eventsOn, .syncNow, .startTicking]
        case .background:
            inForeground = false
            // Saving first: iOS may end the app at any point after this.
            return [.saveNow, .stopTicking, .eventsOff, .syncNow, .scheduleRefresh]
        case .refresh:
            return [.syncNow, .scheduleRefresh]
        }
    }
}
