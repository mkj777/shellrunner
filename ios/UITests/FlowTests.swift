import XCTest

/// The app in the simulator against the real session host that `test.sh` starts.
final class FlowTests: XCTestCase {
    private var app: XCUIApplication!

    override func setUpWithError() throws {
        continueAfterFailure = false
        app = XCUIApplication()
        app.launch()
    }

    private func environment(_ name: String) throws -> String {
        try XCTUnwrap(ProcessInfo.processInfo.environment[name], "Run these through ios/test.sh")
    }

    private func text(_ part: String) -> XCUIElement {
        app.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", part)).firstMatch
    }

    private func see(_ element: XCUIElement, _ seconds: TimeInterval = 20, line: UInt = #line) {
        XCTAssertTrue(element.waitForExistence(timeout: seconds), "missing \(element) at line \(line)\n\(app.debugDescription)", line: line)
    }

    private func type(_ text: String, into id: String) {
        let field = app.descendants(matching: .any)[id].firstMatch
        see(field)
        field.tap()
        field.typeText(text)
    }

    /// Kept in the test result, to look at the screens.
    private func keep(_ name: String) {
        let attachment = XCTAttachment(screenshot: app.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    private func send(_ command: String) {
        type(command, into: "input")
        app.buttons["Send"].tap()
    }

    func testFromTheFirstStartToLeaving() throws {
        see(text("Tailscale"))
        keep("join")
        XCTAssertEqual(app.textFields.count, 0, "nothing is typed to join")
        app.open(try XCTUnwrap(URL(string: environment("PAIR_URL"))))
        see(app.buttons["Join"])
        app.buttons["Join"].tap()

        see(text("online"))
        see(text("api"))
        see(text("Limits"))
        see(text("62%"))
        see(text("Resets in"))
        for tab in ["Workspaces", "New workspace", "Settings"] { see(app.tabBars.buttons[tab]) }
        see(app.images["Claude"].firstMatch)
        see(app.images["Codex"].firstMatch)
        keep("computers")

        // Two computers and none chosen: the app asks which one.
        let studio = app.buttons["computer-studio"]
        see(studio, 40)
        app.tabBars.buttons["New workspace"].tap()
        see(text("Open a terminal on"))
        app.buttons["studio"].tap()
        see(app.descendants(matching: .any)["input"].firstMatch)
        app.navigationBars.buttons.element(boundBy: 0).tap()

        studio.tap()
        XCTAssertTrue(app.buttons["tab-api"].waitForNonExistence(timeout: 20), "only the chosen computer")
        studio.tap()
        see(app.buttons["tab-api"])

        app.buttons["tab-api"].tap()

        send("echo sum-$((40+2))")
        see(text("sum-42"))
        for key in ["Esc", "Shift+Tab", "Ctrl+C"] { see(app.buttons[key]) }
        send("printf 'Pick one\\n❯ 1. Yes\\n  2. No\\n'; read -k1 k; echo \"\\nchose-$k\"")
        see(app.buttons["2. No"])
        app.buttons["2. No"].tap()
        see(text("chose-2"))
        keep("chat")
        XCTAssertFalse(app.tabBars.firstMatch.isHittable, "the chat covers the tab bar")
        app.navigationBars.buttons.element(boundBy: 0).tap()
        for _ in 0..<3 {
            app.buttons["tab-api"].tap()
            see(app.descendants(matching: .any)["input"].firstMatch)
            app.navigationBars.buttons.element(boundBy: 0).tap()
            see(app.tabBars.buttons["Workspaces"])
        }
        XCTAssertTrue(app.tabBars.buttons["Workspaces"].isSelected)

        app.tabBars.buttons["Settings"].tap()
        let folder = app.textFields.matching(
            NSPredicate(format: "identifier BEGINSWITH 'folder-' AND identifier != 'folder-studio'")
        ).firstMatch
        see(folder)
        folder.tap()
        folder.typeText(try environment("WORK") + "\n")
        app.tabBars.buttons["Workspaces"].tap()

        let computer = app.buttons.matching(
            NSPredicate(format: "identifier BEGINSWITH 'computer-' AND identifier != 'computer-studio'")
        ).firstMatch
        computer.tap()
        XCTAssertTrue(computer.isSelected, "new terminals open on the chosen computer")

        app.tabBars.buttons["New workspace"].tap()
        see(app.descendants(matching: .any)["input"].firstMatch)
        app.navigationBars.buttons.element(boundBy: 0).tap()
        see(app.buttons["tab-work"])
        app.buttons["Workspace work"].tap()
        see(app.buttons["New terminal"])
        see(app.buttons["Close workspace"])
        app.buttons["Close workspace"].tap()
        XCTAssertTrue(app.buttons["tab-work"].waitForNonExistence(timeout: 20))

        app.terminate()
        app.launch()
        see(text("online"))

        app.tabBars.buttons["Settings"].tap()
        app.buttons["Invite a device"].tap()
        see(app.staticTexts["invite-code"])
        XCTAssertEqual(app.staticTexts["invite-code"].label.filter(\.isNumber).count, 6)
        app.buttons["Leave group"].tap()
        app.buttons["Leave"].tap()
        see(text("Tailscale"))
    }
}
