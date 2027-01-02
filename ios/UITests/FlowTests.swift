import XCTest

/// The app in the simulator against the real session host that `test.sh` starts.
@MainActor
final class FlowTests: XCTestCase {
    private var app: XCUIApplication!

    private func start(textSize: String? = nil) {
        continueAfterFailure = false
        app = XCUIApplication()
        if let textSize { app.launchArguments += ["-UIPreferredContentSizeCategoryName", textSize] }
        app.launch()
    }

    /// Joins the group through the invitation link that `test.sh` made.
    private func join() throws {
        see(text("Tailscale"))
        keep("join")
        XCTAssertEqual(app.textFields.count, 0, "nothing is typed to join")
        app.open(try XCTUnwrap(URL(string: environment("PAIR_URL"))))
        see(app.buttons["Join"])
        app.buttons["Join"].tap()
        see(text("online"))
        see(app.buttons["tab-api"])
    }

    private func leave() {
        reach(app.buttons["Leave group"])
        app.buttons["Leave group"].tap()
        app.buttons["Leave"].tap()
        see(text("Tailscale"))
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

    /// Scrolls until the control is visible.
    private func reach(_ element: XCUIElement, line: UInt = #line) {
        var tries = 0
        while (!element.exists || !element.isHittable) && tries < 8 {
            app.swipeUp()
            tries += 1
        }
        see(element, line: line)
    }

    /// Types into a field and checks what arrived: under load the simulator's keyboard loses or doubles keys.
    private func fill(_ field: XCUIElement, _ text: String, line: UInt = #line) {
        for _ in 0..<3 {
            field.tap()
            let now = field.value as? String ?? ""
            if !now.isEmpty && now != field.placeholderValue {
                field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: now.count))
            }
            field.typeText(text)
            if field.value as? String == text { return }
        }
        XCTAssertEqual(field.value as? String, text, "the text is typed into its field", line: line)
    }

    private func type(_ text: String, into id: String) {
        let field = app.descendants(matching: .any)[id].firstMatch
        see(field)
        fill(field, text)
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
        start()
        try join()

        // A blocked call waits: the banner opens it, it is shown in full, a tap answers it.
        see(app.buttons["calls-banner"])
        app.buttons["calls-banner"].tap()
        see(text("git push --force origin main"))
        see(text("Git Destructive"))
        see(app.buttons["deny"])
        keep("calls")
        let approve = app.buttons["approve"]
        var scrolled = 0
        while !approve.isHittable && scrolled < 4 {
            app.swipeUp()
            scrolled += 1
        }
        approve.tap()
        see(app.staticTexts["calls-empty"])
        app.buttons["calls-done"].tap()
        XCTAssertTrue(app.buttons["calls-banner"].waitForNonExistence(timeout: 20))

        see(app.buttons["companion-kora"])
        XCTAssertTrue(app.buttons["companion-kora"].label.contains("Main companion"))
        XCTAssertFalse(app.buttons["companion-finn"].label.contains("Main companion"))
        keep("projects")
        app.buttons["companion-kora"].tap()
        see(text("Windows opens"))
        XCTAssertTrue(text("Windows opens").isHittable)
        keep("main")
        app.buttons["Delegated tasks"].tap()
        see(app.buttons["job-t1"])
        app.buttons["Chat"].tap()
        app.buttons["companion-finn"].tap()
        see(text("last good reading"))
        XCTAssertTrue(text("last good reading").isHittable)
        keep("project-chat")
        app.buttons["Back"].tap()
        app.buttons["bar-work"].tap()
        see(app.buttons["job-t1"])
        keep("work")
        app.buttons["job-t1"].tap()
        see(text("Both tests passed"))
        app.buttons["Mark done"].tap()
        see(app.buttons["Pull requests"])
        app.buttons["Pull requests"].tap()
        app.buttons["Issues"].tap()
        app.buttons["bar-workspaces"].tap()
        app.buttons["bar-limits"].tap()
        see(text("62%"))
        see(app.images["Claude"].firstMatch)
        see(app.images["Codex"].firstMatch)
        keep("limits")
        app.buttons["bar-workspaces"].tap()

        reach(app.buttons["bar-new"])
        app.buttons["bar-new"].tap()
        see(text("Open a terminal on"))
        app.buttons["studio"].tap()
        see(app.descendants(matching: .any)["input"].firstMatch)
        app.buttons["Back"].tap()

        app.buttons["computers"].tap()
        app.buttons["studio"].tap()
        XCTAssertTrue(app.buttons["tab-api"].waitForNonExistence(timeout: 20))
        app.buttons["computers"].tap()
        app.buttons["Atlas"].tap()
        see(app.buttons["tab-api"])
        reach(app.buttons["tab-api"])
        app.buttons["tab-api"].tap()

        send("echo sum-$((40+2))")
        see(text("sum-42"))
        for key in ["Esc", "Shift+Tab", "Ctrl+C"] { see(app.buttons[key]) }
        send("printf '\\nPick one\\n❯ 1. Yes\\n  2. No\\n'; read -k1 k; echo \"\\nchose-$k\"")
        see(app.buttons["2. No"])
        app.buttons["2. No"].tap()
        see(text("chose-2"))
        keep("chat")
        app.buttons["Back"].tap()
        for _ in 0..<3 {
            app.buttons["tab-api"].tap()
            see(app.descendants(matching: .any)["input"].firstMatch)
            app.buttons["Back"].tap()
            see(app.buttons["bar-settings"])
        }
        app.buttons["bar-settings"].tap()
        see(text("Your group"))
        XCTAssertFalse(text("Default folder").exists)
        XCTAssertEqual(app.textFields.count, 0)
        keep("settings")
        app.buttons["bar-workspaces"].tap()

        reach(app.buttons["bar-new"])
        app.buttons["bar-new"].tap()
        see(app.descendants(matching: .any)["input"].firstMatch)
        app.buttons["Back"].tap()
        see(app.buttons["tab-work"])
        app.buttons["Workspace work"].tap()
        see(app.buttons["New terminal"])
        see(app.buttons["Close workspace"])
        app.buttons["Close workspace"].tap()
        XCTAssertTrue(app.buttons["tab-work"].waitForNonExistence(timeout: 20))

        app.terminate()
        app.launch()
        see(text("online"))

        app.buttons["bar-settings"].tap()
        reach(app.buttons["Invite a device"])
        app.buttons["Invite a device"].tap()
        reach(app.staticTexts["invite-code"])
        XCTAssertEqual(app.staticTexts["invite-code"].label.filter(\.isNumber).count, 6)
        leave()
    }

    /// Every screen at the largest text size: its controls can still be reached and tapped.
    func testTheLargestTextSize() throws {
        start(textSize: "UICTContentSizeCategoryAccessibilityXXXL")
        try join()

        see(text("1 of 1 online"))
        app.buttons["bar-limits"].tap()
        see(text("62%"))
        keep("limits")
        app.buttons["bar-workspaces"].tap()
        keep("computers")

        reach(app.buttons["tab-api"])
        app.buttons["tab-api"].tap()
        send("echo sum-$((40+2))")
        see(text("sum-42"))
        for key in ["Esc", "Shift+Tab", "Ctrl+C"] { see(app.buttons[key]) }
        XCTAssertTrue(app.buttons["Send"].isHittable, "Send")
        keep("chat")
        app.buttons["Back"].tap()

        app.buttons["bar-settings"].tap()
        keep("settings")
        reach(app.buttons["Invite a device"])
        app.buttons["Invite a device"].tap()
        reach(app.staticTexts["invite-code"])
        leave()
    }
}
