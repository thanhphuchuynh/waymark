import CoreGraphics
import Foundation
import Network
import os
import Testing
import WebKit
@testable import WaymarkKit

private let flowchart = Renderer.Key(kind: .mermaid, source: "graph TD\n  A[Khởi động] --> B[Stop]", dark: false)
private let fraction = Renderer.Key(kind: .inline, source: #"\frac{a}{b}"#, dark: false)
private let tooLong = "This took too long to draw."

private func formula(_ source: String) -> Renderer.Key { .init(kind: .inline, source: source, dark: false) }

private func drawing(_ outcome: Renderer.Outcome?) -> Renderer.Drawing? {
    if case .drawing(let d) = outcome { d } else { nil }
}

private func message(_ outcome: Renderer.Outcome?) -> String? {
    if case .failed(let m) = outcome { m } else { nil }
}

/// A picture for a `draw` of the test's own.
private let blank: Renderer.Outcome = {
    let data = NSMutableData()
    var box = CGRect(x: 0, y: 0, width: 10, height: 10)
    let context = CGContext(consumer: CGDataConsumer(data: data)!, mediaBox: &box, nil)!
    context.beginPDFPage(nil)
    context.endPDFPage()
    context.closePDF()
    return .drawing(.init(pdf: data as Data, size: box.size, baseline: 10)!)
}()

/// The page drawn at its size: how many pixels have ink, how light it is, whether the corner is
/// clear, and the rows from the first with ink to the last.
private func ink(_ d: Renderer.Drawing) -> (pixels: Int, brightness: Double, clearCorner: Bool, rows: ClosedRange<Int>) {
    let w = Int(d.size.width), h = Int(d.size.height)
    let context = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
                            space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    context.drawPDFPage(d.page)
    let bytes = context.data!.assumingMemoryBound(to: UInt8.self)
    let inked = (0..<w * h).filter { bytes[$0 * 4 + 3] > 0 }
    let light = inked.reduce(0.0) { $0 + Double(bytes[$1 * 4]) / Double(bytes[$1 * 4 + 3]) }
    return (inked.count, light / Double(max(1, inked.count)), bytes[3] == 0, (inked.first ?? 0) / w...(inked.last ?? 0) / w)
}

/// Counts who connects to a port on 127.0.0.1.
private final class Listener: Sendable {
    let port: UInt16
    private let listener: NWListener
    private let count = OSAllocatedUnfairLock(initialState: 0)
    var connections: Int { count.withLock { $0 } }

    init() async throws {
        let parameters = NWParameters.tcp
        parameters.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: .any)
        listener = try NWListener(using: parameters)
        listener.newConnectionHandler = { [count] in
            count.withLock { $0 += 1 }
            $0.cancel()
        }
        listener.start(queue: .global())
        while listener.state != .ready { try await Task.sleep(for: .milliseconds(5)) }
        port = listener.port!.rawValue
    }
    deinit { listener.cancel() }
}

/// The web content process of a web view. The name is WebKit's own, so only a test asks for it.
@MainActor private func process(of view: WKWebView?) -> pid_t { view?.value(forKey: "_webProcessIdentifier") as? pid_t ?? 0 }

/// Keeps the web view's process busy for ever.
@MainActor private func hang(_ view: WKWebView?) {
    view?.evaluateJavaScript("while (true) {}", in: nil, in: .defaultClient)
}

@MainActor private func crash(_ view: WKWebView?) {
    let pid = process(of: view)
    #expect(pid > 0)
    if pid > 0 { kill(pid, SIGKILL) }   // 0 would be the tests themselves
}

private func isGone(_ pid: pid_t) async -> Bool { await soon { kill(pid, 0) != 0 } }

@MainActor private func soon(_ done: () -> Bool) async -> Bool {
    let end = ContinuousClock.now + .seconds(20)
    while !done() {
        if ContinuousClock.now > end { return false }
        try? await Task.sleep(for: .milliseconds(10))
    }
    return true
}

/// The real web view, with time enough for a busy Mac.
@MainActor private func patient() -> Renderer {
    let renderer = Renderer()
    renderer.timeout = .seconds(60)
    return renderer
}

/// The web view the renderer made last, as long as something keeps it.
@MainActor private final class Seen {
    weak var view: WKWebView?
    var made = 0
    var onMake: (() -> Void)?
    func isGone() async -> Bool { await soon { view == nil } }
    init(_ renderer: Renderer) {
        renderer.place = { [weak self] in
            self?.view = $0
            self?.made += 1
            self?.onMake?()
        }
    }
}

@MainActor @Suite(.serialized) struct RendererTests {
    @Test func drawsADiagramAndAFormula() async throws {
        let renderer = patient()
        for key in [flowchart, fraction] {
            let outcome = await renderer.render(key)
            let d = try #require(drawing(outcome))
            #expect(d.size.width > 0 && d.size.height > 0)
            #expect(d.page.getBoxRect(CGPDFBox.mediaBox).size == d.size)
            #expect(ink(d).pixels > 50 && ink(d).clearCorner && ink(d).brightness < 0.95)
            if key == fraction { #expect(d.baseline > 0 && d.baseline < d.size.height) }
        }
        let dark = await renderer.render(.init(kind: .inline, source: fraction.source, dark: true))
        #expect(ink(try #require(drawing(dark))).brightness > 0.9)
        #expect(renderer.drawn == 3 && renderer.failed == 0)
    }

    /// WebKit starts a new PDF page every 14,400 points.
    @Test func aTallDiagramIsOnePage() async throws {
        let renderer = patient()
        let source = "graph TD\n" + (0..<170).map { "a\($0) --> a\($0 + 1)" }.joined(separator: "\n")
        let outcome = await renderer.render(.init(kind: .mermaid, source: source, dark: false))
        let d = try #require(drawing(outcome))
        #expect(d.size.height > 15_000 && d.page.getBoxRect(CGPDFBox.mediaBox).size == d.size)
        let rows = ink(d).rows
        #expect(rows.lowerBound < 20 && rows.upperBound > Int(d.size.height) - 20)
    }

    @Test func aMistakeGivesItsMessage() async throws {
        let renderer = patient()
        let diagram = Renderer.Key(kind: .mermaid, source: "graph TD\n  A -->", dark: false)
        let diagramError = try #require(message(await renderer.render(diagram)))
        #expect(diagramError.contains("line") && !diagramError.contains(where: \.isNewline) && diagramError.count <= 300)
        let formulaError = try #require(message(await renderer.render(formula(#"\frac{1}{"#))))
        #expect(formulaError.hasPrefix("Unexpected end of input") && !formulaError.contains(where: \.isNewline) && formulaError.count <= 300)

        // A picture with nothing in it, which WebKit would never make a PDF of.
        #expect(message(await renderer.render(formula(""))) == "There is nothing to draw.")
        #expect(message(await renderer.render(formula(#"\hspace{0pt}"#))) == "There is nothing to draw.")
        #expect(message(await renderer.render(formula(String(repeating: "x", count: 20_001)))) == "This formula is too large to draw.")
        let deep = String(repeating: #"\left("#, count: 400) + "x" + String(repeating: #"\right)"#, count: 400)
        #expect(message(await renderer.render(formula(deep))) == "This formula is too large to draw.")
        let image = "graph TD\n  A@{ img: \"data:image/png;base64,iVBORw0KGgo=\", label: \"x\" }"
        #expect(message(await renderer.render(.init(kind: .mermaid, source: image, dark: false))) == "A diagram can't hold images.")

        #expect(renderer.failed == 7 && message(renderer.cached(diagram)) == diagramError)
        #expect(drawing(await renderer.render(fraction)) != nil)   // and the web view still works
    }

    @Test func nothingIsLoaded() async throws {
        let listener = try await Listener()
        let url = "http://127.0.0.1:\(listener.port)/x.png"
        let renderer = patient()
        let seen = Seen(renderer)
        let sources: [(kind: Renderer.Kind, source: String)] = [
            (.mermaid, "graph TD\n  A[\"<img src='\(url)'> ![x](\(url))\"] --> B[\"\(url)\"]"),
            (.mermaid, "graph TD\n  A --> B\n  click A href \"\(url)\" _blank"),
            (.mermaid, "graph TD\n  A@{ img: \"\(url)\", label: \"x\", w: 60, h: 60 }"),
            (.mermaid, "---\nconfig:\n  securityLevel: loose\n  themeCSS: \"@import url(\(url)); rect { fill: url(\(url)); }\"\n  fontFamily: \"url(\(url))\"\n---\ngraph TD\n  A --> B"),
            (.inline, #"\includegraphics{\#(url)}"#),
            (.block, #"\href{\#(url)}{x} \url{\#(url)} \htmlStyle{background: url(\#(url))}{x}"#),
        ]
        for s in sources { #expect(drawing(await renderer.render(.init(kind: s.kind, source: s.source, dark: false))) != nil, "\(s.source)") }
        try await Task.sleep(for: .seconds(1))
        #expect(listener.connections == 0)

        // The same if a library let something through: the page itself has no way out.
        let page = try #require(seen.view)
        for world in [WKContentWorld.page, .defaultClient] {
            _ = try? await page.callAsyncJavaScript("""
                document.body.innerHTML = `<img src="${url}"><iframe src="${url}"></iframe><link rel="stylesheet" href="${url}">
                  <object data="${url}"></object><video src="${url}"></video><p style="background: url(${url})">x</p>
                  <img src="data:," onerror="document.title = 'script'">
                  <img src='data:image/svg+xml,<svg xmlns="http://www.w3.org/2000/svg"><image href="${url}"/></svg>'>`;
                new Image().src = url;
                fetch(url).catch(() => {});
                navigator.sendBeacon?.(url);
                try { new WebSocket(url.replace("http", "ws")) } catch {}
                window.open(url);
                location.href = url;
                """, arguments: ["url": url], contentWorld: world)
        }
        page.loadHTMLString("<title>second</title>", baseURL: nil)
        try await Task.sleep(for: .seconds(1))
        #expect(listener.connections == 0)
        // No script of the page's own ran, and it is still the first page.
        #expect(try await page.callAsyncJavaScript("return document.title", contentWorld: .defaultClient) as? String == "")
        _ = try? await URLSession(configuration: .ephemeral).data(from: URL(string: url)!)
        #expect(listener.connections > 0)   // the listener does listen
    }

    @Test func aSlowPictureIsGivenUp() async throws {
        let renderer = Renderer()
        #expect(renderer.timeout == .seconds(5))
        let seen = Seen(renderer)
        // Before the page has loaded it isn't the picture's fault: said, but not remembered.
        renderer.timeout = .milliseconds(1)
        #expect(message(await renderer.render(fraction)) == tooLong)
        #expect(await seen.isGone())
        #expect(renderer.cached(fraction) == nil && seen.made == 2)
        renderer.timeout = .seconds(60)
        #expect(drawing(await renderer.render(fraction)) != nil)

        // A picture that never ends, also the second time: then it is remembered. Its web views go,
        // and with them the busy processes.
        var busy: [pid_t] = []
        renderer.timeout = .milliseconds(300)
        seen.onMake = { renderer.timeout = .milliseconds(300) }   // loading has its own, begun by now
        renderer.reached = {
            guard $0 == .drawing else { return }
            renderer.timeout = .seconds(60)
            busy.append(process(of: seen.view))
            hang(seen.view)
        }
        #expect(message(await renderer.render(flowchart)) == tooLong)
        #expect(message(renderer.cached(flowchart)) == tooLong)
        #expect(busy.count == 2 && Set(busy).count == 2 && !busy.contains(0))
        for pid in busy { #expect(await isGone(pid)) }
        (renderer.reached, seen.onMake) = (nil, nil)
        renderer.timeout = .seconds(60)
        #expect(drawing(await renderer.render(formula("x^2"))) != nil)
        #expect(renderer.drawn == 2 && renderer.failed == 2)
    }

    /// The app was paused, or the Mac was busy: that says nothing about the picture.
    @Test func aPictureThatWasSlowOnceIsDrawn() async throws {
        let renderer = patient()
        let seen = Seen(renderer)
        #expect(drawing(await renderer.render(fraction)) != nil)
        renderer.timeout = .milliseconds(300)
        renderer.reached = {
            guard $0 == .drawing else { return }
            renderer.reached = nil
            renderer.timeout = .seconds(60)
            hang(seen.view)
        }
        #expect(drawing(await renderer.render(flowchart)) != nil)
        #expect(drawing(renderer.cached(flowchart)) != nil)
        #expect(seen.made == 2 && renderer.drawn == 2 && renderer.failed == 0)
    }

    /// WebKit is quick with it, but each time it shows the main thread would stand still.
    @Test func aPictureThatTakesLongToPaintIsRefused() async throws {
        func sankey(_ links: Int) -> Renderer.Key {
            let rows = (0..<links).map { "a\($0 % 10),b\($0 % 13 + $0 / 130 * 13),\($0 % 9 + 1)" }
            return .init(kind: .mermaid, source: "sankey-beta\n" + rows.joined(separator: "\n"), dark: false)
        }
        let renderer = patient()
        let seen = Seen(renderer)
        #expect(message(await renderer.render(sankey(4000))) == tooLong)
        #expect(message(renderer.cached(sankey(4000))) == tooLong && renderer.failed == 1)
        let tall = "graph TD\n" + (0..<170).map { "a\($0) --> a\($0 + 1)" }.joined(separator: "\n")
        let wide = "graph TD\n" + (0..<450).map { "a\($0 % 40) --> b\($0)" }.joined(separator: "\n")
        let gantt = "gantt\n dateFormat YYYY-MM-DD\n" + (0..<60).map { "section s\($0 / 6)\n t\($0) : 2026-01-\($0 % 18 + 10), 5d" }.joined(separator: "\n")
        for source in [sankey(100).source, flowchart.source, tall, wide, gantt] {
            #expect(drawing(await renderer.render(.init(kind: .mermaid, source: source, dark: false))) != nil, "\(source.prefix(20))")
        }
        #expect(seen.made == 1)   // a second try would paint no faster
    }

    /// The others don't wait for the second try.
    @Test func theSecondTryGoesToTheEndOfTheLine() async throws {
        var asked: [String] = []
        let renderer = Renderer { key in
            asked.append(key.source)
            if key.source == "slow" { try? await Task.sleep(for: .seconds(asked.contains("last") ? 0 : 600)) }
            return blank
        }
        renderer.timeout = .milliseconds(50)
        let all = ["slow", "next", "last"].map { s in Task { await renderer.render(formula(s)) } }
        for t in all { #expect(drawing(await t.value) != nil) }
        #expect(asked == ["slow", "next", "last", "slow"])
        #expect(renderer.drawn == 3 && renderer.failed == 0)
    }

    @Test func aCrashedWebViewIsReplaced() async throws {
        let renderer = patient()
        let seen = Seen(renderer)
        #expect(drawing(await renderer.render(fraction)) != nil)
        crash(seen.view)   // with nothing to draw
        #expect(await seen.isGone())
        // Once while a picture is drawn: it is drawn all the same.
        renderer.reached = {
            guard $0 == .drawing else { return }
            renderer.reached = nil
            crash(seen.view)
        }
        #expect(drawing(await renderer.render(flowchart)) != nil)
        #expect(seen.made == 3 && renderer.failed == 0)
        // Each time: it is the picture.
        renderer.reached = { if $0 == .drawing { crash(seen.view) } }
        #expect(message(await renderer.render(formula("bad"))) == tooLong)
        #expect(message(renderer.cached(formula("bad"))) == tooLong)
        renderer.reached = nil
        #expect(drawing(await renderer.render(formula("x^2"))) != nil)
        #expect(renderer.drawn == 3 && renderer.failed == 1)
    }

    @Test func theCacheAnswersAtOnceAndKeeps200() async throws {
        var asked: [String] = []
        let renderer = Renderer { key in
            asked.append(key.source)
            try? await Task.sleep(for: .milliseconds(1))
            return key.source == "bad" ? .failed("no") : blank
        }
        async let first = renderer.render(formula("0")), second = renderer.render(formula("0"))
        let both = await [first, second]
        #expect(both.allSatisfy { drawing($0) != nil } && asked == ["0"])
        #expect(message(await renderer.render(formula("bad"))) == "no")
        #expect(message(await renderer.render(formula("bad"))) == "no")
        #expect(asked == ["0", "bad"] && renderer.drawn == 1 && renderer.failed == 1)

        for i in 1..<199 { _ = await renderer.render(formula("\(i)")) }   // 200 with "0" and "bad"
        #expect(renderer.cached(formula("0")) != nil)                      // used again just now
        _ = await renderer.render(formula("one more"))
        #expect(renderer.cached(formula("bad")) == nil)                    // so this one was used longest ago
        #expect(renderer.cached(formula("0")) != nil && renderer.cached(formula("1")) != nil)
        #expect(renderer.cached(.init(kind: .block, source: "0", dark: false)) == nil)
        #expect(renderer.cached(.init(kind: .inline, source: "0", dark: true)) == nil)
    }

    @Test func picturesAreDrawnOneAtATimeInOrder() async throws {
        var asked: [String] = [], now = 0, most = 0
        let renderer = Renderer { key in
            asked.append(key.source)
            now += 1
            most = max(most, now)
            try? await Task.sleep(for: .milliseconds(2))
            now -= 1
            return blank
        }
        let all = (0..<20).map { i in Task { await renderer.render(formula("\(i)")) } }
        for t in all { #expect(drawing(await t.value) != nil) }
        #expect(asked == (0..<20).map(String.init) && most == 1)
    }

    @Test func aPictureThatFinishesAfterALockIsNotKept() async throws {
        let (gate, open) = AsyncStream<Void>.makeStream()
        var asked: [String] = []
        let renderer = Renderer { key in
            asked.append(key.source)
            for await _ in gate { break }
            return blank
        }
        let drawn = Task { await renderer.render(formula("drawn")) }
        let waiting = Task { await renderer.render(formula("waiting")) }
        while asked.isEmpty { await Task.yield() }
        renderer.drop()
        #expect(await drawn.value == nil)   // at once: `draw` still hasn't answered
        #expect(await waiting.value == nil)
        open.finish()
        try await Task.sleep(for: .milliseconds(50))
        #expect(renderer.cached(formula("drawn")) == nil && renderer.cached(formula("waiting")) == nil)
        #expect(asked == ["drawn"] && renderer.drawn == 0)
        #expect(drawing(await renderer.render(formula("drawn"))) != nil)   // and it goes on after the lock

        // Two wait for one picture, and the first to get it locks: the second gets nothing.
        let two = (0..<2).map { _ in
            Task {
                guard await renderer.render(formula("shared")) != nil else { return 0 }
                renderer.drop()
                return 1
            }
        }
        #expect(await two[0].value + two[1].value == 1)
    }

    /// The real web view, with a lock at each moment of a picture and others waiting in line.
    @Test(arguments: Renderer.Step.allCases) func aLockAtAnyMoment(_ moment: Renderer.Step) async throws {
        let renderer = patient()
        let seen = Seen(renderer)
        var pid: pid_t = 0
        renderer.reached = { step in
            guard step == moment else { return }
            // A turn of the main loop later: WebKit is at work by then.
            Task {
                pid = process(of: seen.view)
                renderer.reached = nil
                renderer.drop()
            }
        }
        let keys = [flowchart, fraction, formula("x^2")]
        let asked = keys.map { key in Task { await renderer.render(key) } }
        for t in asked { #expect(await t.value == nil) }
        #expect(await seen.isGone())
        #expect(seen.made == 1)
        try await Task.sleep(for: .milliseconds(500))
        #expect(keys.allSatisfy { renderer.cached($0) == nil } && renderer.drawn == 0 && renderer.failed == 0)
        if pid > 0 { #expect(await isGone(pid)) }
        #expect(drawing(await renderer.render(fraction)) != nil && seen.made == 2)
    }

    #if os(macOS)
    /// As the iPhone app may have to: in a window, one point large.
    @Test func aPlacedWebViewDrawsTheSame() async throws {
        let long = Renderer.Key(kind: .inline, source: "a + b = c + d + e + f", dark: false)
        let renderer = patient()
        let alone = [try #require(drawing(await renderer.render(long))), try #require(drawing(await renderer.render(flowchart)))]
        renderer.drop()
        let host = NSView(frame: NSRect(x: 0, y: 0, width: 10, height: 10))
        renderer.place = {
            $0.frame = NSRect(x: 0, y: 0, width: 1, height: 1)
            host.addSubview($0)
        }
        let placed = [try #require(drawing(await renderer.render(long))), try #require(drawing(await renderer.render(flowchart)))]
        #expect(host.subviews.count == 1)
        #expect(placed.map(\.size) == alone.map(\.size) && placed.map { ink($0).pixels } == alone.map { ink($0).pixels })
        renderer.drop()
        #expect(host.subviews.isEmpty)
    }
    #endif

    /// A lock in the turns of the main loop just after a picture arrives, as the next one begins.
    @Test(arguments: 0...4) func aLockBetweenTwoPictures(_ turns: Int) async throws {
        let renderer = patient()
        let seen = Seen(renderer)
        for again in [true, false] {
            let line = ["a", "b"].map { s in Task { await renderer.render(formula(s)) } }
            #expect(drawing(await renderer.render(fraction)) != nil)
            for _ in 0..<turns { await Task.yield() }
            renderer.drop()
            let made = seen.made
            if again {
                #expect(drawing(await renderer.render(formula("c"))) != nil)
                #expect(seen.made == made + 1)
                renderer.drop()
            } else {
                try await Task.sleep(for: .milliseconds(300))
                #expect(seen.made == made)
            }
            #expect(await seen.isGone())
            for t in line { _ = await t.value }
        }
    }

    #if os(macOS)
    /// As on the iPhone, where nothing ends a busy process: the app itself lets go of the picture.
    @Test(arguments: [Renderer.Step.drawing, .printing]) func aLockFreesAStuckPicture(_ moment: Renderer.Step) async throws {
        var renderer: Renderer? = patient()
        weak let gone = renderer
        renderer?.endsProcess = false
        let seen = Seen(renderer!)
        #expect(drawing(await renderer!.render(fraction)) != nil)
        let pid = process(of: seen.view)
        #expect(pid > 0)
        defer { if pid > 0 { kill(pid, SIGKILL) } }
        var stuck = false
        renderer?.reached = {
            guard $0 == moment else { return }
            hang(seen.view)
            stuck = true
        }
        let asked = Task { [renderer] in await renderer!.render(flowchart) }
        #expect(await soon { stuck })
        renderer?.drop()
        #expect(await asked.value == nil)
        #expect(await seen.isGone())
        renderer = nil
        // What still waits for WebKit would hold the renderer, and the picture's source with it.
        #expect(await soon { gone == nil })
        #expect(kill(pid, 0) == 0)   // it was the stuck one
    }
    #endif

    @Test func theWebViewGoesWhenThereIsNoWork() async throws {
        let renderer = patient()
        let seen = Seen(renderer)
        #expect(renderer.idle == .seconds(30))
        renderer.idle = .milliseconds(200)
        #expect(drawing(await renderer.render(fraction)) != nil)
        let pid = process(of: seen.view)
        #expect(pid > 0 && kill(pid, 0) == 0)
        #expect(await isGone(pid))
        #expect(await seen.isGone())
        #expect(renderer.cached(fraction) != nil)   // the pictures stay
        #expect(drawing(await renderer.render(flowchart)) != nil && seen.made == 2)
    }
}
