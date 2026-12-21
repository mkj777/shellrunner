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
        see(text("api"))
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

    /// Scrolls until the element is built and clear of the tab bar, which would take its tap.
    private func reach(_ element: XCUIElement, line: UInt = #line) {
        let bar = app.buttons["bar-new"]
        var tries = 0
        while (!element.exists || element.frame.maxY > bar.frame.minY) && tries < 8 {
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

        // Closed, the limits show only what is nearly used up.
        see(app.buttons["limits"])
        XCTAssertFalse(text("62%").exists)
        app.buttons["limits"].tap()
        see(text("62%"))
        for bar in ["workspaces", "new", "settings"] { see(app.buttons["bar-\(bar)"]) }
        reach(app.images["Claude"].firstMatch)
        reach(app.images["Codex"].firstMatch)
        keep("limits")
        var down = 0
        while (!app.buttons["limits"].isHittable) && down < 8 {
            app.swipeDown()
            down += 1
        }
        app.buttons["limits"].tap()
        keep("computers")

        // A folded computer hides its workspaces.
        let line = app.buttons.matching(
            NSPredicate(format: "identifier BEGINSWITH 'fold-' AND identifier != 'fold-studio'")
        ).firstMatch
        reach(line)
        line.tap()
        XCTAssertTrue(app.buttons["tab-api"].waitForNonExistence(timeout: 20))
        line.tap()
        see(app.buttons["tab-api"])

        // Two computers and none chosen: the app asks which one.
        let studio = app.buttons["computer-studio"]
        var up = 0
        while (!studio.exists || studio.frame.minY < 100) && up < 8 {
            app.swipeDown()
            up += 1
        }
        see(studio, 40)
        app.buttons["bar-new"].tap()
        see(text("Open a terminal on"))
        app.buttons["studio"].tap()
        see(app.descendants(matching: .any)["input"].firstMatch)
        app.buttons["Back"].tap()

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
        XCTAssertFalse(app.buttons["bar-workspaces"].isHittable, "the chat covers the tab bar")
        app.buttons["Back"].tap()
        for _ in 0..<3 {
            app.buttons["tab-api"].tap()
            see(app.descendants(matching: .any)["input"].firstMatch)
            app.buttons["Back"].tap()
            see(app.buttons["bar-workspaces"])
        }
        XCTAssertTrue(app.buttons["bar-workspaces"].isSelected)

        app.buttons["bar-settings"].tap()
        let folder = app.textFields.matching(
            NSPredicate(format: "identifier BEGINSWITH 'folder-' AND identifier != 'folder-studio'")
        ).firstMatch
        see(folder)
        keep("settings")
        let work = try environment("WORK")
        fill(folder, work)
        XCTAssertEqual(folder.value as? String, work, "the folder is typed into its field")
        folder.typeText("\n")
        app.buttons["bar-workspaces"].tap()

        let computer = app.buttons.matching(
            NSPredicate(format: "identifier BEGINSWITH 'computer-' AND identifier != 'computer-studio'")
        ).firstMatch
        computer.tap()
        XCTAssertTrue(computer.isSelected, "new terminals open on the chosen computer")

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

        see(app.buttons["limits"])
        app.buttons["limits"].tap()
        see(text("62%"))
        keep("limits")
        app.buttons["limits"].tap()
        for bar in ["workspaces", "new", "settings"] { XCTAssertTrue(app.buttons["bar-\(bar)"].isHittable, "bar-\(bar)") }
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
