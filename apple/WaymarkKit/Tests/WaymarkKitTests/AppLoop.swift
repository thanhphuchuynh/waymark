#if os(macOS)
import AppKit

/// Runs steps in the app's own loop, where undo groups close as they do in the app: in an event, as keys come, or between two.
/// Every test with an undo manager turns this one: once it has run in a process, a plain run loop closes no group any more.
@MainActor final class AppLoop: NSObject {
    typealias Step = (inEvent: Bool, run: () -> Void)
    private var left: ArraySlice<Step>

    @discardableResult init(_ steps: [Step]) {
        left = steps[...]
        super.init()
        let monitor = NSEvent.addLocalMonitorForEvents(matching: .applicationDefined) { [unowned self] e in
            if e.subtype.rawValue == 7 { step() }
            return e
        }
        next()
        NSApplication.shared.run()
        monitor.map(NSEvent.removeMonitor)
    }

    @objc private func step() {
        guard let step = left.popFirst() else { return NSApplication.shared.stop(nil) }   // after this event
        step.run()
        next()
    }
    private func next() {
        // Later: a posted event ends the run loop it is posted in. Not in this one, that is the tests' own, and the process ends.
        perform(left.first?.inEvent == false ? #selector(step) : #selector(post), with: nil, afterDelay: 0)
    }
    @objc private func post() {
        NSApplication.shared.postEvent(NSEvent.otherEvent(with: .applicationDefined, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: 0,
                                                          context: nil, subtype: 7, data1: 0, data2: 0)!, atStart: false)
    }
}
#endif
