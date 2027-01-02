import XCTest
@testable import ShellrunnerKit

/// The phone against real session hosts over the real protocol.
@MainActor
final class PhoneTests: XCTestCase {
    private var hosts: [TestHost] = []
    private var phones: [Phone] = []

    override func tearDown() async throws {
        phones.forEach { $0.stop() }
        phones = []
        hosts.forEach { $0.stop() }
        hosts = []
    }

    private func host(peers: String = "127.0.0.1:1", port: Int? = nil) throws -> TestHost {
        let host = try TestHost(port: port, peers: peers)
        hosts.append(host)
        return host
    }

    private func phone(_ store: MemoryStore = MemoryStore()) -> Phone {
        let phone = Phone(store: store, name: "Test iPhone")
        phones.append(phone)
        return phone
    }

    private func link(to host: TestHost) throws -> PairingLink {
        let invite = try host.local("group.invite")
        return try XCTUnwrap(PairingLink(url: invite["url"] as! String))
    }

    /// A phone that joined `host` and sees it online.
    private func joined(to host: TestHost, store: MemoryStore = MemoryStore()) async throws -> Phone {
        let phone = phone(store)
        try await phone.join(link(to: host))
        try await eventually("online") { phone.computers.first?.online == true && phone.computers.first?.snapshot != nil }
        return phone
    }

    private func newShell(_ phone: Phone) async throws -> (computer: String, tab: String) {
        let computer = try XCTUnwrap(phone.computers.first).id
        _ = try hosts[0].local("settings.set", ["startDir": hosts[0].work.path])
        let tab = try await phone.newWorkspace(on: computer)
        try await eventually("the tab") { phone.computers[0].snapshot?.tabs[tab] != nil }
        return (computer, tab)
    }

    func testJoiningByCodeShowsTheComputerWithItsWorkspaces() async throws {
        let host = try host()
        _ = try host.local("workspace.create", ["name": "api"])
        let phone = try await joined(to: host)
        XCTAssertTrue(phone.isJoined)
        let computer = phone.computers[0]
        XCTAssertFalse(computer.name.isEmpty)
        XCTAssertEqual(computer.snapshot?.workspaces.map(\.name).contains("api"), true)
        XCTAssertEqual(computer.snapshot?.accounts.map(\.kind), ["claude", "codex"])
    }

    func testAWrongCodeIsSaidAndTheRightOneStillWorks() async throws {
        let host = try host()
        let right = try link(to: host)
        let wrong = try XCTUnwrap(PairingLink(url: "shellrunner://pair?address=\(right.address)&code=\(right.code == "000000" ? "000001" : "000000")"))
        let phone = phone()
        do {
            try await phone.join(wrong)
            XCTFail("joined with a wrong code")
        } catch {
            XCTAssertEqual(error as? HostError, .badCode)
        }
        XCTAssertFalse(phone.isJoined)
        try await phone.join(right)
        XCTAssertTrue(phone.isJoined)
    }

    func testAComputerThatIsNotThere() async throws {
        let phone = phone()
        do {
            try await phone.join(XCTUnwrap(PairingLink(url: "shellrunner://pair?address=127.0.0.1:1&code=000000")))
            XCTFail("joined nobody")
        } catch {
            XCTAssertEqual(error as? HostError, .unreachable)
        }
        XCTAssertTrue(HostError.unreachable.localizedDescription.contains("Tailscale"))
    }

    func testTheKeyAndTheGroupAreStillThereAfterARestartOfTheApp() async throws {
        let host = try host()
        let store = MemoryStore()
        let first = try await joined(to: host, store: store)
        let key = try XCTUnwrap(store.load()).secret
        first.stop()
        let second = phone(store)
        second.start()
        try await eventually("online again") { second.computers.first?.online == true }
        XCTAssertEqual(store.load()?.secret, key)
    }

    func testEveryComputerOfTheGroupIsShownAlsoOneThatJoinsLater() async throws {
        let first = try host()
        let phone = try await joined(to: first)
        let invite = try first.local("group.invite")
        let second = try host(peers: invite["address"] as! String)
        _ = try second.local("group.join", ["code": invite["code"] as! String])
        try await eventually("both computers", seconds: 40) { phone.computers.filter(\.online).count == 2 }
    }

    func testAComputerThatGoesAwayIsNotReachableAndComesBack() async throws {
        let port = Int.random(in: 40000..<60000)
        let host = try host(port: port)
        let phone = try await joined(to: host)
        host.kill()
        try await eventually("offline") { phone.computers[0].online == false }
        XCTAssertNotNil(phone.unreachableHint)
        try host.start()
        try await eventually("back", seconds: 40) { phone.computers[0].online }
        XCTAssertNil(phone.unreachableHint)
    }

    func testAnIdleConnectionStaysUp() async throws {
        let host = try host()
        let phone = try await joined(to: host)
        var lost = false
        let end = Date().addingTimeInterval(36)
        while Date() < end {
            lost = lost || !phone.computers[0].online
            try await Task.sleep(for: .milliseconds(250))
        }
        XCTAssertFalse(lost)
    }

    func testAShellIsReadAsTextAndTakesCommandsAndCtrlC() async throws {
        _ = try host()
        let phone = try await joined(to: hosts[0])
        let (computer, tab) = try await newShell(phone)
        let chat = try await phone.chat(computer, tab)
        try await chat.send("echo sum-$((40+2))")
        try await eventually("the output") { chat.items.contains { $0.role == .output && $0.text.contains("sum-42") } }
        try await chat.send("sleep 30; echo slept")
        try await Task.sleep(for: .seconds(1))
        try await chat.press(.interrupt)
        try await chat.send("echo after-$((1+1))")
        try await eventually("a prompt again", seconds: 10) { chat.items.contains { $0.text.contains("after-2") } }
    }

    func testAQuestionOnScreenShowsAsChoicesAndAnswering() async throws {
        _ = try host()
        let phone = try await joined(to: hosts[0])
        let (computer, tab) = try await newShell(phone)
        let chat = try await phone.chat(computer, tab)
        try await chat.send("printf '\\nPick one\\n❯ 1. Yes\\n  2. No\\n'; read -k1 k; echo \"\\nchose-$k\"")
        try await eventually("the question") { chat.question?.choices.map(\.label) == ["Yes", "No"] }
        XCTAssertEqual(chat.question?.text, "Pick one")
        try await chat.choose(XCTUnwrap(chat.question?.choices[1]))
        try await eventually("the answer") { chat.items.contains { $0.text.contains("chose-2") } }
    }

    func testEscAndShiftTabArriveAsKeys() async throws {
        _ = try host()
        let phone = try await joined(to: hosts[0])
        let (computer, tab) = try await newShell(phone)
        let chat = try await phone.chat(computer, tab)
        try await chat.send("cat -v")
        try await Task.sleep(for: .seconds(1))
        try await chat.press(.escape)
        try await chat.press(.shiftTab)
        try await chat.press(.enter)
        try await eventually("the keys") { chat.items.contains { $0.text.contains("^[^[[Z") } }
        try await chat.press(.interrupt)
    }

    func testAnAgentsConversationAndItsNewMessages() async throws {
        let host = try host()
        let phone = try await joined(to: host)
        let (computer, tab) = try await newShell(phone)
        _ = try host.local("settings.set", ["chatView": true])
        let transcript = host.root.appending(path: "session.jsonl")
        let lines = [
            #"{"type":"user","message":{"content":"fix the build"}}"#,
            #"{"type":"assistant","message":{"content":[{"type":"text","text":"Looking."},{"type":"tool_use","name":"Bash","input":{"command":"cargo build"}}]}}"#,
        ]
        try (lines.joined(separator: "\n") + "\n").write(to: transcript, atomically: true, encoding: .utf8)
        try host.hook(tab, [
            "hook_event_name": "UserPromptSubmit", "session_id": "0b8f6c1e-1111-2222-3333-444455556666",
            "cwd": host.work.path, "transcript_path": transcript.path, "prompt": "fix the build",
        ])
        try await eventually("the agent") {
            let tab = phone.computers[0].snapshot?.tabs[tab]
            return tab?.agent == "claude" && tab?.status == "working"
        }
        let chat = try await phone.chat(computer, tab)
        try await eventually("the history") { chat.items.count == 3 }
        XCTAssertEqual(chat.items.map(\.role), [.user, .agent, .tool])
        XCTAssertEqual(chat.items[2].text, "Bash cargo build")
        XCTAssertTrue(chat.items[2].detail?.contains("cargo build") == true)
        try await eventually("the companion") { phone.computers[0].snapshot?.companion(for: tab) != nil }
        var person = try XCTUnwrap(phone.computers[0].snapshot?.companion(for: tab))
        person.name = "Rio"
        person.shape = "ears"
        try await phone.update(computer, companion: person)
        try await eventually("the new identity") { phone.computers[0].snapshot?.companion(for: tab) == person }
        let handle = try FileHandle(forWritingTo: transcript)
        try handle.seekToEnd()
        try handle.write(contentsOf: Data((#"{"type":"assistant","message":{"content":"Fixed."}}"# + "\n").utf8))
        try handle.close()
        try await eventually("the new message") { chat.items.last?.text == "Fixed." }
    }

    func testTheChatOpenedLastGoesOnAfterAReconnect() async throws {
        _ = try host()
        let phone = try await joined(to: hosts[0])
        let (computer, first) = try await newShell(phone)
        var chats = [try await phone.chat(computer, first)]
        for _ in 0..<5 {
            let tab = try await phone.newTab(on: computer, workspace: phone.computers[0].snapshot!.workspaces[0].id)
            try await eventually("the tab") { phone.computers[0].snapshot?.tabs[tab] != nil }
            chats.append(try await phone.chat(computer, tab))
        }
        phone.reconnect()
        try await eventually("online again") { phone.computers[0].online }
        try await Task.sleep(for: .seconds(1))
        let last = chats.last!
        try await last.send("echo last-$((6*7))")
        try await eventually("its output", seconds: 10) { last.items.contains { $0.text.contains("last-42") } }
    }

    func testThePhoneNeverResizesATerminal() async throws {
        _ = try host()
        let phone = try await joined(to: hosts[0])
        let (computer, tab) = try await newShell(phone)
        let before = phone.computers[0].snapshot?.tabs[tab]?.size
        let chat = try await phone.chat(computer, tab)
        try await chat.send("echo ok")
        try await eventually("output") { chat.items.contains { $0.text.contains("ok") } }
        XCTAssertEqual(phone.computers[0].snapshot?.tabs[tab]?.size, before)
    }

    func testOpeningAndClosing() async throws {
        let host = try host()
        let phone = try await joined(to: host)
        let (computer, first) = try await newShell(phone)
        let workspace = try XCTUnwrap(phone.computers[0].snapshot?.workspace(of: first))
        XCTAssertEqual(phone.computers[0].snapshot?.tabs[first]?.cwd.hasSuffix("work"), true)
        XCTAssertTrue(phone.computers[0].snapshot?.folders.contains { $0.hasSuffix("work") } == true)
        let second = try await phone.newTab(on: computer, workspace: workspace.id)
        try await eventually("two tabs") { phone.computers[0].snapshot?.tabs(of: workspace.id).count == 2 }
        try await phone.closeTab(computer, second, force: false)
        try await eventually("one tab") { phone.computers[0].snapshot?.tabs[second] == nil }

        try host.hook(first, [
            "hook_event_name": "SessionStart", "session_id": "0b8f6c1e-1111-2222-3333-444455556666",
            "cwd": host.work.path,
        ])
        try await eventually("the agent") { phone.computers[0].snapshot?.tabs[first]?.agent == "claude" }
        try host.hook(first, [
            "hook_event_name": "UserPromptSubmit", "session_id": "0b8f6c1e-1111-2222-3333-444455556666",
            "cwd": host.work.path,
        ])
        try await eventually("working") { phone.computers[0].snapshot?.tabs[first]?.busy == true }
        for close in [
            { try await phone.closeTab(computer, first, force: false) },
            { try await phone.closeWorkspace(computer, workspace.id, force: false) },
        ] {
            do {
                try await close()
                XCTFail("closed a working agent without asking")
            } catch {
                XCTAssertEqual(error as? HostError, .agentRunning)
            }
        }
        try await phone.closeWorkspace(computer, workspace.id, force: true)
        try await eventually("gone") { phone.computers[0].snapshot?.workspaces.contains { $0.id == workspace.id } == false }
    }

    func testInvitingAndLeaving() async throws {
        let host = try host()
        let store = MemoryStore()
        let phone = try await joined(to: host, store: store)
        let invite = try await phone.invite()
        let other = self.phone()
        try await other.join(XCTUnwrap(PairingLink(url: invite.url)))
        XCTAssertTrue(other.isJoined)
        try await phone.leave()
        XCTAssertFalse(phone.isJoined)
        XCTAssertNil(store.load())
        XCTAssertTrue(phone.computers.isEmpty)
    }

    func testLeavingWorksWhenNoComputerCanBeReached() async throws {
        let host = try host()
        let store = MemoryStore()
        let phone = try await joined(to: host, store: store)
        phone.stop()
        try await phone.leave()
        XCTAssertFalse(phone.isJoined)
        XCTAssertNil(store.load())
        XCTAssertTrue(phone.computers.isEmpty)
    }

    func testARemovedPhoneIsOut() async throws {
        let host = try host()
        let store = MemoryStore()
        let phone = try await joined(to: host, store: store)
        let id = try XCTUnwrap(phone.memberId)
        _ = try host.local("group.remove", ["member": id])
        try await eventually("removed") { !phone.isJoined }
        XCTAssertNil(store.load())
        XCTAssertEqual(phone.notice, HostError.removed.localizedDescription)
    }

    func testANotificationOpensTheChatOfItsComputer() async throws {
        _ = try host()
        let phone = try await joined(to: hosts[0])
        let (computer, tab) = try await newShell(phone)
        let key = PushCrypto.newKey()
        let sent = PushContent(
            computerId: computer, computer: phone.computers[0].name, workspace: "work", tab: tab, event: .done)
        let route = try PushCrypto.open(PushCrypto.seal(sent, key: key), key: key).route
        XCTAssertNotNil(phone.computers.first { $0.id == route.computer })
        let chat = try await phone.chat(route.computer, route.tab)
        XCTAssertEqual(chat.tab, tab)
    }

    func testTheLimitsAComputerSendsStayUpToDate() async throws {
        let host = try host()
        let phone = try await joined(to: host)
        let file = host.root.appending(path: "home/.claude/shellrunner-limits.json")
        for used in [12.0, 57.0] {
            let limits = #"{"at":\#(Date().timeIntervalSince1970),"rate_limits":{"five_hour":{"used_percentage":\#(used),"resets_at":4102444800},"seven_day":{"used_percentage":1,"resets_at":4102444800}}}"#
            try limits.write(to: file, atomically: true, encoding: .utf8)
            try await eventually("\(used)%", seconds: 60) {
                phone.computers[0].snapshot?.usage[".claude"]?.fiveHour?.utilization == used
            }
        }
    }

    func testAHeldCallIsSeenAndAnsweredOnThePhone() async throws {
        let host = try host()
        let phone = try await joined(to: host)
        let (computer, tab) = try await newShell(phone)
        XCTAssertTrue(phone.heldCalls.isEmpty)
        let blocked = { (command: String) -> [String: Any] in
            ["pane": tab, "session": "s1", "cwd": "/tmp", "tool": "Bash", "input": ["command": command],
             "reason": "[Git Destructive]"]
        }
        for command in ["git push -f", "git reset --hard"] {
            _ = try host.local("calls.blocked", blocked(command))
        }
        try await eventually("both calls") { phone.heldCalls.count == 2 }
        let first = phone.heldCalls[0].call
        XCTAssertEqual(first.call, "git push -f")
        XCTAssertEqual(first.reason, "[Git Destructive]")
        XCTAssertFalse(first.isPrompt)

        try await phone.decide(computer, first.id, yes: true)
        XCTAssertEqual(phone.heldCalls.map(\.call.call), ["git reset --hard"])
        try await phone.decide(computer, phone.heldCalls[0].call.id, yes: false)
        XCTAssertTrue(phone.heldCalls.isEmpty)
        for (command, passes) in [("git reset --hard", false), ("git push -f", true), ("git push -f", false)] {
            XCTAssertEqual(try host.local("calls.pass", blocked(command))["allow"] as? Bool, passes, command)
        }
    }

    func testAnOlderAppSaysSo() async throws {
        let host = try host()
        let phone = phone()
        phone.protocolVersion = 2
        do {
            try await phone.join(link(to: host))
            XCTFail("an old app got in")
        } catch {
            XCTAssertEqual(error as? HostError, .outdated)
        }
    }
}
