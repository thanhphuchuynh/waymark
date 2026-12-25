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
    func isGone() async -> Bool { await soon { view == nil } }
    init(_ renderer: Renderer) {
        renderer.place = { [weak self] in
            self?.view = $0
            self?.made += 1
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
        let image = "graph TD\n  A@{ img: \"data:image/png;base64,iVBORw0KGgo=\", label: \"x\" }"
        #expect(message(await renderer.render(.init(kind: .mermaid, source: image, dark: false))) == "A diagram can't hold images.")

        #expect(renderer.failed == 6 && message(renderer.cached(diagram)) == diagramError)
        #expect(drawing(await renderer.render(fraction)) != nil)   // and the web view still works
    }

    @Test func nothingIsLoaded() async throws {
        let listener = try await Listener()
        let url = "http://127.0.0.1:\(listener.port)/x.png"
        let renderer = patient()
        let seen = Seen(renderer)
        let sources: [(Renderer.Kind, String)] = [
            (.mermaid, "graph TD\n  A[\"<img src='\(url)'> ![x](\(url))\"] --> B[\"\(url)\"]"),
            (.mermaid, "graph TD\n  A --> B\n  click A href \"\(url)\" _blank"),
            (.mermaid, "graph TD\n  A@{ img: \"\(url)\", label: \"x\", w: 60, h: 60 }"),
            (.mermaid, "---\nconfig:\n  securityLevel: loose\n  themeCSS: \"@import url(\(url)); rect { fill: url(\(url)); }\"\n  fontFamily: \"url(\(url))\"\n---\ngraph TD\n  A --> B"),
            (.inline, #"\includegraphics{\#(url)}"#),
            (.block, #"\href{\#(url)}{x} \url{\#(url)} \htmlStyle{background: url(\#(url))}{x}"#),
        ]
        for (kind, source) in sources { #expect(await renderer.render(.init(kind: kind, source: source, dark: false)) != nil) }
        try await Task.sleep(for: .seconds(1))
        #expect(listener.connections == 0)

        // The same if a library let something through: the page itself has no way out.
        let page = try #require(seen.view)
        for world in [WKContentWorld.page, .defaultClient] {
            _ = try? await page.callAsyncJavaScript("""
                document.body.innerHTML = `<img src="${url}"><iframe src="${url}"></iframe><link rel="stylesheet" href="${url}">
                  <object data="${url}"></object><video src="${url}"></video><p style="background: url(${url})">x</p>
                  <img src='data:image/svg+xml,<svg xmlns="http://www.w3.org/2000/svg"><image href="${url}"/></svg>'>`;
                new Image().src = url;
                fetch(url).catch(() => {});
                navigator.sendBeacon?.(url);
                try { new WebSocket(url.replace("http", "ws")) } catch {}
                window.open(url);
                location.href = url;
                """, arguments: ["url": url], contentWorld: world)
        }
        try await Task.sleep(for: .seconds(1))
        #expect(listener.connections == 0)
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
        #expect(renderer.cached(fraction) == nil)
        renderer.timeout = .seconds(60)
        #expect(drawing(await renderer.render(fraction)) != nil)
        #expect(seen.made == 2)

        // A picture that never ends: its web view goes, and with it the busy process.
        let busy = process(of: seen.view)
        #expect(busy > 0)
        seen.view?.evaluateJavaScript("while (true) {}", in: nil, in: .defaultClient)
        renderer.timeout = .milliseconds(300)
        #expect(message(await renderer.render(flowchart)) == tooLong)
        #expect(message(renderer.cached(flowchart)) == tooLong)
        renderer.timeout = .seconds(60)
        #expect(drawing(await renderer.render(formula("x^2"))) != nil)
        #expect(seen.made == 3 && renderer.drawn == 2 && renderer.failed == 2)
        #expect(await isGone(busy))
    }

    @Test func aCrashedWebViewIsReplaced() async throws {
        let renderer = patient()
        let seen = Seen(renderer)
        #expect(drawing(await renderer.render(fraction)) != nil)
        crash(seen.view)   // with nothing to draw
        #expect(await seen.isGone())
        // And while a picture is drawn.
        renderer.reached = { if $0 == .drawing { crash(seen.view) } }
        #expect(message(await renderer.render(flowchart)) == tooLong)
        #expect(message(renderer.cached(flowchart)) == tooLong)
        renderer.reached = nil
        #expect(drawing(await renderer.render(formula("x^2"))) != nil)
        #expect(seen.made == 3)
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
