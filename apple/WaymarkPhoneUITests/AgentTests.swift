import Network
import XCTest

@MainActor
final class AgentTests: XCTestCase {
    private var app: XCUIApplication!
    private var vault: URL!

    override func setUp() async throws {
        continueAfterFailure = false
        // Under /tmp so the test runner can read the app's app-endpoint.json.
        vault = URL(filePath: "/tmp/\(UUID().uuidString)")
        let dir = vault!
        addTeardownBlock { try? FileManager.default.removeItem(at: dir) }
        app = XCUIApplication()
        app.launchArguments = ["--data-dir", vault.path, "-didStart", "YES", "--agent-endpoint"]
        app.launch()
        XCTAssertTrue(app.navigationBars["Waymark"].waitForExistence(timeout: 10))
    }

    private var body: XCUIElement { app.textViews["body"] }
    private var bar: XCUIElement {
        app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Claude Code changed 1 line · '")).firstMatch
    }

    private func bodyBecomes(_ text: String) {
        let shown = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value == %@", text), object: body)
        XCTAssertEqual(XCTWaiter().wait(for: [shown], timeout: 5), .completed)
    }

    /// A note "a\nb\nc" open in the editor, then line 2 rewritten to "B" through the endpoint.
    private func agentEdit() async throws {
        app.buttons["New Note"].firstMatch.tap()
        let title = app.textFields["title"]
        XCTAssertTrue(title.waitForExistence(timeout: 5))
        title.tap()
        title.typeText("Plan")
        body.tap()
        body.typeText("a\nb\nc")
        // The user stopped typing a moment ago, so the agent's change is shown at once.
        try await Task.sleep(for: .seconds(1))
        let hits = try await agentCall(vault, tool: "search_notes", args: ["query": "Plan"])
        let id = try XCTUnwrap(hits.firstMatch(of: /\(id: ([^)]+)\)/)).1
        _ = try await agentCall(vault, tool: "update_note", args: ["id": String(id), "body": "a\nB\nc"])
        bodyBecomes("a\nB\nc")
        XCTAssertTrue(bar.waitForExistence(timeout: 5))
    }

    private func review() {
        app.buttons["Review"].tap()
        XCTAssertTrue(app.navigationBars["Changes by Claude Code"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["Removed: b"].exists)
        XCTAssertTrue(app.staticTexts["Added: B"].exists)
    }

    private func screenshot(_ name: String) {
        let a = XCTAttachment(screenshot: app.screenshot())
        a.name = name
        a.lifetime = .keepAlways
        add(a)
    }

    func testAgentEditShowsBarAndKeepClearsIt() async throws {
        try await agentEdit()
        screenshot("bar")
        review()
        screenshot("review")
        app.buttons["Keep"].tap()
        XCTAssertTrue(bar.waitForNonExistence(timeout: 5))
        XCTAssertEqual(body.value as? String, "a\nB\nc")
    }

    func testUndoPutsTheTextBack() async throws {
        try await agentEdit()
        review()
        app.buttons["Undo agent edit"].tap()
        XCTAssertTrue(bar.waitForNonExistence(timeout: 5))
        bodyBecomes("a\nb\nc")
    }
}

/// One tool call through the app's agent endpoint, the way `waymark-mcp` makes it
/// (the `agentCall` of WaymarkKit's `AgentReviewTests`).
private func agentCall(_ dir: URL, tool: String, args: [String: String]) async throws -> String {
    let ep = try JSONSerialization.jsonObject(with: Data(contentsOf: dir.appending(path: "app-endpoint.json"))) as! [String: Any]
    let port = try XCTUnwrap(NWEndpoint.Port(rawValue: UInt16(ep["port"] as! Int)))
    var req = try JSONSerialization.data(withJSONObject: ["token": ep["token"]!, "agent": "Claude Code", "tool": tool, "args": args])
    req.append(0x0A)
    let c = NWConnection(host: "127.0.0.1", port: port, using: .tcp)
    c.start(queue: .global())
    defer { c.cancel() }
    c.send(content: req, completion: .contentProcessed { _ in })
    let data: Data = try await withCheckedThrowingContinuation { k in
        c.receiveMessage { d, _, _, e in
            if let e { k.resume(throwing: e) } else { k.resume(returning: d ?? Data()) }
        }
    }
    let reply = try JSONSerialization.jsonObject(with: data) as! [String: Any]
    return try XCTUnwrap(reply["ok"] as? String, reply["err"] as? String ?? "no reply")
}
