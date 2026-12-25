import CoreGraphics
import Foundation
import WebKit

/// Draws a note's diagrams and formulas, one at a time, in a hidden web view that is offline.
/// Pictures live in memory only, and go when a note locks.
@MainActor public final class Renderer {
    public enum Kind: String, Sendable { case mermaid, inline, block }

    public struct Key: Hashable, Sendable {
        public let kind: Kind, source: String, dark: Bool
        public init(kind: Kind, source: String, dark: Bool) {
            (self.kind, self.source, self.dark) = (kind, source, dark)
        }
    }

    /// A PDF page as large as the picture is next to 16 pt text. `baseline` is measured from its top.
    public struct Drawing: @unchecked Sendable {
        public let page: CGPDFPage, size: CGSize, baseline: CGFloat
        private let document: CGPDFDocument   // a page holds it only weakly

        init?(pdf: Data, size: CGSize, baseline: CGFloat) {
            guard var document = CGDataProvider(data: pdf as CFData).flatMap({ CGPDFDocument($0) }) else { return nil }
            if document.numberOfPages > 1 {
                guard let joined = Self.joined(document, size) else { return nil }
                document = joined
            }
            guard let page = document.page(at: 1) else { return nil }
            (self.page, self.size, self.baseline, self.document) = (page, size, baseline, document)
        }

        /// WebKit starts a new page every 14,400 points: here they are one again, from the top down.
        private static func joined(_ pages: CGPDFDocument, _ size: CGSize) -> CGPDFDocument? {
            let data = NSMutableData()
            var box = CGRect(origin: .zero, size: size), top = size.height
            guard let context = CGDataConsumer(data: data).flatMap({ CGContext(consumer: $0, mediaBox: &box, nil) }) else { return nil }
            context.beginPDFPage(nil)
            for page in (1...pages.numberOfPages).compactMap(pages.page(at:)) {
                let part = page.getBoxRect(.mediaBox)
                top -= part.height
                context.saveGState()
                context.translateBy(x: 0, y: top)
                context.clip(to: part)
                context.drawPDFPage(page)
                context.restoreGState()
            }
            context.endPDFPage()
            context.closePDF()
            return CGDataProvider(data: data).flatMap { CGPDFDocument($0) }
        }
    }

    public enum Outcome: Sendable { case drawing(Drawing), failed(String) }

    /// For one picture, from its turn to its PDF. Loading the page has as long again: a slow start
    /// isn't the picture's fault.
    public var timeout: Duration = .seconds(5)
    /// Gets each new web view. On the Mac it draws outside a window. An app where it doesn't puts it
    /// in one, out of sight; the renderer takes it out again.
    public var place: ((WKWebView) -> Void)?
    public private(set) var drawn = 0, failed = 0

    /// How long the web view stays with nothing to draw.
    var idle: Duration = .seconds(30)
    /// The moments of a picture, for the tests that lock at each.
    enum Step: CaseIterable { case loading, drawing, printing }
    var reached: ((Step) -> Void)?

    private let given: ((Key) async -> Outcome)?
    private var cache: [Key: (outcome: Outcome, used: Int)] = [:]
    private var uses = 0
    /// The pictures asked for and not there yet. Each waits for the one before it.
    private var jobs: [Key: Task<Outcome?, Never>] = [:]
    private var last: Task<Outcome?, Never>?
    private var turn: Turn?
    private var page: Page?
    private var resting: Task<Void, Never>?
    /// Goes up with each lock: whatever was asked for before it is no one's any more.
    private var generation = 0

    /// `draw`: instead of the web view (tests pass their own).
    public init(draw: ((Key) async -> Outcome)? = nil) { given = draw }

    public func cached(_ key: Key) -> Outcome? {
        guard let outcome = cache[key]?.outcome else { return nil }
        uses += 1
        cache[key]?.used = uses
        return outcome
    }

    /// Nil: a note locked meanwhile, so the picture is gone.
    public func render(_ key: Key) async -> Outcome? {
        if let outcome = cached(key) { return outcome }
        let asked = generation
        let outcome = await (jobs[key] ?? enqueue(key)).value
        return asked == generation ? outcome : nil
    }

    /// A note locked: every picture goes, and the web view with the last one in it.
    public func drop() {
        generation += 1
        cache = [:]
        jobs = [:]
        last = nil
        closePage()
        end(nil)
    }

    private func enqueue(_ key: Key) -> Task<Outcome?, Never> {
        resting?.cancel()
        let before = last, asked = generation
        let job = Task { () -> Outcome? in
            _ = await before?.value
            guard asked == generation else { return nil }
            let outcome = await take(key)
            guard asked == generation else { return nil }
            jobs[key] = nil
            if jobs.isEmpty { rest() }
            return outcome
        }
        jobs[key] = job
        last = job
        return job
    }

    // MARK: One picture's turn

    /// The first answer ends it: the picture, the clock, a crash or a lock. WebKit may answer
    /// later or never, so nothing waits for it alone.
    private final class Turn {
        let key: Key
        let answer: CheckedContinuation<Outcome?, Never>
        var clock: Task<Void, Never>?
        /// The page is there: from now on a failure is the picture's own, and is remembered.
        var started: Bool
        init(_ key: Key, _ answer: CheckedContinuation<Outcome?, Never>, started: Bool) {
            (self.key, self.answer, self.started) = (key, answer, started)
        }
    }

    private func take(_ key: Key) async -> Outcome? {
        await withCheckedContinuation { answer in
            let turn = Turn(key, answer, started: given != nil || page != nil)
            self.turn = turn
            startClock()
            Task {
                let outcome = if let given { await given(key) } else { await drawOnPage(turn) }
                guard turn === self.turn else { return }
                if let outcome { end(outcome) } else { giveUp() }
            }
        }
    }

    private func startClock() {
        turn?.clock?.cancel()
        turn?.clock = Task { [weak self, timeout] in
            // Not while the device sleeps.
            try? await Task.sleep(for: timeout, tolerance: nil, clock: .suspending)
            if !Task.isCancelled { self?.giveUp() }
        }
    }

    private func end(_ outcome: Outcome?) {
        guard let turn else { return }
        self.turn = nil
        turn.clock?.cancel()
        if let outcome {
            if case .drawing = outcome { drawn += 1 } else { failed += 1 }
            if turn.started { remember(outcome, for: turn.key) }
        }
        turn.answer.resume(returning: outcome)
    }

    private func remember(_ outcome: Outcome, for key: Key) {
        uses += 1
        cache[key] = (outcome, uses)
        if cache.count > 200, let oldest = cache.min(by: { $0.value.used < $1.value.used }) { cache[oldest.key] = nil }
    }

    // MARK: The web view

    /// Too slow, crashed, or it couldn't load. Whatever the web view is busy with goes with it.
    private func giveUp() {
        closePage()
        end(.failed("This took too long to draw."))
    }

    private func closePage() {
        resting?.cancel()
        page?.close()
        page = nil
    }

    private func rest() {
        resting = Task { [weak self, idle] in
            try? await Task.sleep(for: idle)
            if !Task.isCancelled { self?.closePage() }
        }
    }

    /// Nil: no picture and no message, so the web view is no good.
    private func drawOnPage(_ turn: Turn) async -> Outcome? {
        if page == nil {
            let new = Page { [weak self] in self?.giveUp() }
            page = new
            if let view = new.view { place?(view) }
            reached?(.loading)
            guard await new.load(), turn === self.turn else { return nil }
            turn.started = true
            startClock()
        }
        reached?(.drawing)
        guard let answer = await page?.draw(turn.key), turn === self.turn else { return nil }
        if let error = answer.error { return .failed(error) }
        reached?(.printing)
        guard let pdf = await page?.pdf(answer.size) else { return nil }
        return Drawing(pdf: pdf, size: answer.size, baseline: answer.baseline).map { .drawing($0) }
    }
}

/// The hidden web view. The text it draws can come from anyone, so it runs no script but ours,
/// out of the page's reach, and has no way to load anything.
@MainActor private final class Page: NSObject, WKNavigationDelegate {
    private static let world = WKContentWorld.world(name: "waymark")

    /// Nil once closed. Nothing else in here holds it, not even a call that waits for an answer:
    /// one that never comes would keep a busy web view alive.
    private(set) var view: WKWebView?
    private let crashed: () -> Void
    private var loading: CheckedContinuation<Bool, Never>?
    private var opened = false

    init(crashed: @escaping () -> Void) {
        self.crashed = crashed
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        configuration.defaultWebpagePreferences.allowsContentJavaScript = false
        view = WKWebView(frame: CGRect(x: 0, y: 0, width: 800, height: 600), configuration: configuration)
        super.init()
        view?.navigationDelegate = self
    }

    func close() {
        view?.navigationDelegate = nil
        view?.removeFromSuperview()
        #if os(macOS)
        // A process busy with a picture that never ends outlives its web view, at full speed, and
        // nothing public stops it. WebKit's own call does; the Mac app isn't in the App Store.
        let kill = NSSelectorFromString("_killWebContentProcessAndResetState")
        if view?.responds(to: kill) == true { _ = view?.perform(kill) }
        #endif
        view = nil
        loaded(false)
    }

    func load() async -> Bool {
        guard let script = Self.resource("js"), let style = Self.resource("css") else { return false }
        // Blocks what the page's policy and the navigation delegate would miss. WebKit keeps the
        // compiled rule in a file; there is nothing of a note in it.
        let store = WKContentRuleListStore(url: .temporaryDirectory.appending(path: "waymark-render-rules"))
        let rules = try? await store?.compileContentRuleList(
            forIdentifier: "nothing", encodedContentRuleList: #"[{"trigger":{"url-filter":".*"},"action":{"type":"block"}}]"#)
        guard let rules, let controller = view?.configuration.userContentController else { return false }
        controller.add(rules)
        controller.addUserScript(WKUserScript(source: script, injectionTime: .atDocumentEnd, forMainFrameOnly: true, in: Self.world))
        // The viewport is for the iPhone: a point of the page is a point of the picture.
        let html = """
            <!DOCTYPE html><html><head><meta charset="utf-8">
            <meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:">
            <meta name="viewport" content="width=device-width, initial-scale=1, minimum-scale=1, maximum-scale=1">
            <style>\(style) html { -webkit-text-size-adjust: none; }</style></head><body></body></html>
            """
        return await withCheckedContinuation {
            loading = $0
            _ = view?.loadHTMLString(html, baseURL: nil)
        }
    }

    private static func resource(_ type: String) -> String? {
        Bundle.module.url(forResource: "render", withExtension: type, subdirectory: "Render")
            .flatMap { try? String(contentsOf: $0, encoding: .utf8) }
    }

    /// What `waymarkRender.draw` answers.
    struct Answer: Sendable {
        var size = CGSize.zero, baseline: CGFloat = 0, error: String?

        init?(_ value: Any) {
            guard let value = value as? [String: Any] else { return nil }
            error = value["error"] as? String
            guard error == nil else { return }
            guard let width = value["width"] as? Double, let height = value["height"] as? Double,
                  let baseline = value["baseline"] as? Double, width > 0, height > 0 else { return nil }
            (size, self.baseline) = (CGSize(width: width, height: height), baseline)
        }
    }

    func draw(_ key: Renderer.Key) async -> Answer? {
        // The source is an argument, never part of the code.
        let arguments: [String: Any] = ["kind": key.kind.rawValue, "source": key.source, "dark": key.dark]
        return await withCheckedContinuation { done in
            guard let view else { return done.resume(returning: nil) }
            view.callAsyncJavaScript("return await waymarkRender.draw(kind, source, dark)",
                                     arguments: arguments, in: nil, in: Self.world) { result in
                done.resume(returning: (try? result.get()).flatMap { Answer($0) })
            }
        }
    }

    func pdf(_ size: CGSize) async -> Data? {
        let configuration = WKPDFConfiguration()
        configuration.rect = CGRect(origin: .zero, size: size)
        configuration.allowTransparentBackground = true
        return await withCheckedContinuation { done in
            guard let view else { return done.resume(returning: nil) }
            view.createPDF(configuration: configuration) { done.resume(returning: try? $0.get()) }
        }
    }

    private func loaded(_ ok: Bool) {
        loading?.resume(returning: ok)
        loading = nil
    }

    // MARK: WKNavigationDelegate

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
        defer { opened = true }
        return opened ? .cancel : .allow
    }
    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) { loaded(true) }
    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: any Error) { loaded(false) }
    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: any Error) { loaded(false) }
    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) { crashed() }
}
