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

        /// Whether it is painted in a second, tried at about the size it is shown. Each time it shows, the main thread
        /// paints it, and nothing can stop that. Counted is the processor's time for this thread, not the time other
        /// programs take. A slow core still needs 3 to 4 times as long as a fast one: a Sankey diagram of roughly 300 to
        /// 1,500 links may be drawn on one Mac, or one day, and refused on another. In parts, so that a slow one stops
        /// soon after its second.
        func isQuickToPaint() -> Bool {
            let k = min(1, 800 / size.width, 2000 / size.height), height = size.height / 16
            guard let context = CGContext(data: nil, width: Int((size.width * k).rounded(.up)), height: Int((height * k).rounded(.up)), bitsPerComponent: 8,
                                          bytesPerRow: 0, space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
            let start = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID)
            context.scaleBy(x: k, y: k)
            for _ in 0..<16 {
                context.drawPDFPage(page)
                context.translateBy(x: 0, y: -height)
                if clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID) - start > 1_000_000_000 { return false }
            }
            return true
        }
    }

    public enum Outcome: Sendable { case drawing(Drawing), failed(String) }

    /// For one picture, from its turn to its answer. Loading the page has as long again: a slow start
    /// isn't the picture's fault.
    public var timeout: Duration = .seconds(5)
    /// Gets each new web view. On the Mac it draws outside a window. An app where it doesn't puts it
    /// in one, out of sight; the renderer takes it out again.
    public var place: ((WKWebView) -> Void)?
    public private(set) var drawn = 0, failed = 0

    /// How long the web view stays with nothing to draw.
    var idle: Duration = .seconds(30)
    /// The moments of a picture, for the tests that lock at each.
    enum Step: CaseIterable { case loading, drawing, printing, painting }
    var reached: ((Step) -> Void)?
    /// Off in a test: as on the iPhone (see `Page.close`).
    var endsProcess = true

    private static let tooLong = "This took too long to draw."
    private let given: ((Key) async -> Outcome)?
    private var cache: [Key: (outcome: Outcome, used: Int)] = [:]
    private var uses = 0
    /// The pictures to draw, in order, and who waits for each.
    private var line: [Key] = []
    private var callers: [Key: [CheckedContinuation<Outcome?, Never>]] = [:]
    private var working = false
    /// Given up once: their second try is the last.
    private var tried: Set<Key> = []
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
        let outcome = await withCheckedContinuation { ask(key, $0) }
        return asked == generation ? outcome : nil
    }

    func ask(_ key: Key, _ caller: CheckedContinuation<Outcome?, Never>) {
        if callers[key] == nil { line.append(key) }
        callers[key, default: []].append(caller)
        if !working { work() }
    }

    /// A note locked: every picture goes, and the web view with the last one in it.
    public func drop() {
        generation += 1
        let waiting = callers.values.joined()
        (cache, line, callers, tried, working) = ([:], [], [:], [], false)
        closePage()
        end(.dropped)
        for caller in waiting { caller.resume(returning: nil) }
    }

    /// Draws what is in line, one at a time, until there is no more or a note locks.
    private func work() {
        working = true
        resting?.cancel()
        let asked = generation
        Task {
            while asked == generation {
                guard let key = line.first else {
                    working = false
                    return rest()
                }
                line.removeFirst()
                let end = await take(key)
                guard asked == generation else { return }
                switch end {
                case .outcome(let outcome): answer(key, outcome, remember: true)
                // Slow or crashed once says little about the picture: the app was paused, or the Mac
                // was busy. So it gets another try, after the others. Twice, it is the picture, unless
                // the page never loaded.
                case .gaveUp(let loaded):
                    if tried.insert(key).inserted { line.append(key) } else {
                        answer(key, .failed(Self.tooLong), remember: loaded)
                    }
                case .dropped: return
                }
            }
        }
    }

    private func answer(_ key: Key, _ outcome: Outcome, remember: Bool) {
        if case .drawing = outcome { drawn += 1 } else { failed += 1 }
        tried.remove(key)
        if remember {
            uses += 1
            cache[key] = (outcome, uses)
            if cache.count > 200, let oldest = cache.min(by: { $0.value.used < $1.value.used }) { cache[oldest.key] = nil }
        }
        for caller in callers.removeValue(forKey: key) ?? [] { caller.resume(returning: outcome) }
    }

    // MARK: One picture's turn

    private enum End { case outcome(Outcome), gaveUp(loaded: Bool), dropped }

    /// The first answer ends it: the picture, the clock, a crash or a lock. WebKit may answer
    /// later or never, so nothing waits for it alone.
    private final class Turn {
        let key: Key
        let ended: CheckedContinuation<End, Never>
        var clock: Task<Void, Never>?
        init(_ key: Key, _ ended: CheckedContinuation<End, Never>) { (self.key, self.ended) = (key, ended) }
    }

    private func take(_ key: Key) async -> End {
        await withCheckedContinuation {
            let turn = Turn(key, $0)
            self.turn = turn
            startClock()
            Task {
                guard turn === self.turn else { return }   // a lock came before this began
                let outcome = if let given { await given(key) } else { await drawOnPage(turn) }
                guard turn === self.turn else { return }
                if let outcome { end(.outcome(outcome)) } else { giveUp() }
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

    private func end(_ how: End) {
        guard let turn else { return }
        self.turn = nil
        turn.clock?.cancel()
        turn.ended.resume(returning: how)
    }

    // MARK: The web view

    /// Too slow, crashed, or it couldn't load. Whatever the web view is busy with goes with it.
    private func giveUp() {
        let loaded = given != nil || page?.isLoaded == true
        closePage()
        end(.gaveUp(loaded: loaded))
    }

    private func closePage() {
        resting?.cancel()
        page?.close(endsProcess: endsProcess)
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
            startClock()
        }
        reached?(.drawing)
        guard let answer = await page?.draw(turn.key), turn === self.turn else { return nil }
        if let error = answer.error { return .failed(error) }
        reached?(.printing)
        guard let pdf = await page?.pdf(answer.size), let drawing = Drawing(pdf: pdf, size: answer.size, baseline: answer.baseline) else { return nil }
        reached?(.painting)
        let isQuick = await Task.detached(priority: .userInitiated) { drawing.isQuickToPaint() }.value
        return isQuick ? .drawing(drawing) : .failed(Self.tooLong)
    }
}

/// The hidden web view. The text it draws can come from anyone, so it runs no script but ours,
/// out of the page's reach, and has no way to load anything.
@MainActor private final class Page: NSObject, WKNavigationDelegate {
    private static let world = WKContentWorld.world(name: "waymark")

    /// Nil once closed. Nothing else in here holds it, not even a call that waits for an answer:
    /// one that never comes would keep a busy web view alive.
    private(set) var view: WKWebView?
    private(set) var isLoaded = false
    private let crashed: () -> Void
    private enum Reply: Sendable { case loaded, drawn(Answer), pdf(Data), png(String) }
    private var waiting: CheckedContinuation<Reply?, Never>?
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

    /// Asks the web view, and waits for WebKit's reply or for `close`: a busy page may never reply,
    /// and what waits holds the picture's source.
    private func ask(_ question: (WKWebView) -> Void) async -> Reply? {
        await withCheckedContinuation {
            waiting = $0
            if let view { question(view) } else { reply(nil) }
        }
    }

    private func reply(_ reply: Reply?) {
        waiting?.resume(returning: reply)
        waiting = nil
    }

    func close(endsProcess: Bool) {
        view?.navigationDelegate = nil
        view?.removeFromSuperview()
        #if os(macOS)
        // A process busy with a picture that never ends outlives its web view, at full speed, and
        // nothing public stops it. WebKit's own call does; the Mac app isn't in the App Store.
        let kill = NSSelectorFromString("_killWebContentProcessAndResetState")
        if endsProcess, view?.responds(to: kill) == true { _ = view?.perform(kill) }
        #endif
        view = nil
        reply(nil)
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
        isLoaded = await ask { $0.loadHTMLString(html, baseURL: nil) } != nil
        return isLoaded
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
        let drawn = await ask {
            $0.callAsyncJavaScript("return await waymarkRender.draw(kind, source, dark)",
                                   arguments: arguments, in: nil, in: Self.world) { [weak self] result in
                self?.reply((try? result.get()).flatMap { Answer($0) }.map { .drawn($0) })
            }
        }
        return if case .drawn(let answer) = drawn { answer } else { nil }
    }

    func pdf(_ size: CGSize) async -> Data? {
        let configuration = WKPDFConfiguration()
        configuration.rect = CGRect(origin: .zero, size: size)
        configuration.allowTransparentBackground = true
        let made = await ask {
            $0.createPDF(configuration: configuration) { [weak self] in self?.reply((try? $0.get()).map { .pdf($0) }) }
        }
        return if case .pdf(let data) = made { data } else { nil }
    }

    // MARK: WKNavigationDelegate

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
        defer { opened = true }
        return opened ? .cancel : .allow
    }
    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) { reply(.loaded) }
    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: any Error) { reply(nil) }
    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: any Error) { reply(nil) }
    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) { crashed() }
}

#if os(macOS)
/// The SVG drawings of an import as PNG, which the vault takes. On a page of its own: the renderer's goes
/// when a note locks.
@MainActor final class Drawings {
    /// For one drawing. Loading the page has as long again.
    var timeout: Duration = .seconds(20)
    private var page: Page?
    private var closed = false

    /// Nil: it is no drawing, nothing of it would show, or it takes too long.
    func png(_ svg: Data) async -> Data? {
        // Without its page there is no drawing: that takes two tries as well, but only for the first one.
        var loaded = false
        defer { if !loaded { closed = true } }
        // Slow or crashed once says little about the drawing: the Mac may be busy. Twice, it is the drawing.
        for _ in 0..<2 where !closed {
            if page?.view == nil {
                let new = Page { [weak self] in self?.page?.close(endsProcess: true) }
                page = new
                guard await inTime(new, { await new.load() }) else {
                    new.close(endsProcess: true)
                    continue
                }
            }
            loaded = true
            guard let page else { return nil }
            let png = await inTime(page) { await page.png(svg) }
            if page.view != nil { return png }
        }
        return nil
    }

    /// Ends what it is busy with, too.
    func close() {
        closed = true
        page?.close(endsProcess: true)
    }

    private func inTime<T>(_ page: Page, _ work: () async -> T) async -> T {
        let clock = Task { [timeout] in
            // Not while the Mac sleeps.
            try? await Task.sleep(for: timeout, tolerance: nil, clock: .suspending)
            if !Task.isCancelled { page.close(endsProcess: true) }
        }
        defer { clock.cancel() }
        return await work()
    }
}

extension Page {
    /// In an `<img>` no script runs and nothing is loaded. The same sizes as on Windows and Linux (`drawn` in
    /// ImportSection.tsx): twice the drawing's own, so that its text stays sharp, and for one without a size that
    /// of its viewBox.
    private static let drawing = """
        const img = new Image()
        await new Promise((ok, no) => { img.onload = ok; img.onerror = no; img.src = 'data:image/svg+xml;base64,' + svg })
        const text = new TextDecoder().decode(Uint8Array.from(atob(svg), (c) => c.charCodeAt(0)))
        const root = new DOMParser().parseFromString(text, 'image/svg+xml').documentElement
        const [, , across, down] = (root.getAttribute('viewBox') ?? '').trim().split(/[\\s,]+/).map(Number)
        if (across === 0 || down === 0 || Math.max(across, down) > 1e7) return null
        const sized = ['width', 'height'].some((a) => /^\\s*[\\d.]+[^%]*$/.test(root.getAttribute(a) ?? ''))
        const boxed = !sized && down > 0 && across > img.naturalWidth
        const [w, h] = boxed ? [across, down] : [img.naturalWidth, img.naturalHeight]
        const scale = Math.min(2, 8192 / Math.max(w, h))
        const canvas = document.createElement('canvas')
        canvas.width = Math.round(w * scale)
        canvas.height = Math.round(h * scale)
        canvas.getContext('2d').drawImage(img, 0, 0, canvas.width, canvas.height)
        return canvas.toDataURL('image/png').split('base64,')[1]
        """

    fileprivate func png(_ svg: Data) async -> Data? {
        let arguments = await Task.detached { ["svg": svg.base64EncodedString()] }.value
        let made = await ask {
            $0.callAsyncJavaScript(Self.drawing, arguments: arguments, in: nil, in: Self.world) { [weak self] result in
                self?.reply(((try? result.get()) as? String).map { .png($0) })
            }
        }
        guard case .png(let text) = made else { return nil }
        return await Task.detached {
            guard var png = Data(base64Encoded: text), png.count > 33 else { return nil }
            // Behind the header: 144 dots an inch (pHYs), so that it is shown at the drawing's own size.
            png.insert(contentsOf: [0, 0, 0, 9, 112, 72, 89, 115, 0, 0, 22, 37, 0, 0, 22, 37, 1, 73, 82, 36, 240], at: 33)
            return png
        }.value
    }
}
#endif
