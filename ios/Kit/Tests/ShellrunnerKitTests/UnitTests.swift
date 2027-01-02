import CryptoKit
import XCTest
@testable import ShellrunnerKit

final class IdentityTests: XCTestCase {
    static let secret = String(repeating: "01", count: 32)
    static let key = "8a88e3dd7409f195fd52db2d3cba5d72ca6709bf1d94121bf3748801b40f6f5c"

    func testKeyAndIdAreTheOnesTheHostDerives() throws {
        let identity = try XCTUnwrap(Identity(secret: Self.secret))
        XCTAssertEqual(identity.key, Self.key)
        XCTAssertEqual(identity.id, "95bbfbb1f0ef8f23")
    }

    func testSignaturesVerify() throws {
        let identity = Identity()
        let signature = identity.sign("hello")
        XCTAssertTrue(Identity.verify(key: identity.key, message: "hello", signature: signature))
        XCTAssertFalse(Identity.verify(key: identity.key, message: "hallo", signature: signature))
    }

    func testSignedTexts() {
        XCTAssertEqual(Identity.greeting(server: "s", id: "i", nonce: "n"), "shellrunner-hello\ns\ni\nn")
        XCTAssertEqual(
            Identity.entry(id: "i", kind: "phone", key: "k", rev: 1, address: "", name: "Phone"),
            "shellrunner-member\ni\nphone\nk\n1\n\nPhone")
    }

    func testThePhoneEntryIsSignedAndItsNameIsClean() {
        let identity = Identity()
        let member = Member.phone(identity, name: "My\nPhone" + String(repeating: "x", count: 80))
        XCTAssertEqual(member.kind, "phone")
        XCTAssertEqual(member.address, "")
        XCTAssertEqual(member.name.count, 60)
        XCTAssertFalse(member.name.contains("\n"))
        XCTAssertTrue(Identity.verify(
            key: identity.key,
            message: Identity.entry(
                id: member.id, kind: member.kind, key: member.key, rev: member.rev,
                address: member.address, name: member.name),
            signature: member.sig))
    }
}

final class PairingTests: XCTestCase {
    func testAScannedLink() throws {
        let link = try XCTUnwrap(PairingLink(
            url: "shellrunner://pair?address=100.1.2.3:47615&code=012345&name=Max%E2%80%99s%20Mac%20%26%20Co"))
        XCTAssertEqual(link.address, "100.1.2.3:47615")
        XCTAssertEqual(link.code, "012345")
        XCTAssertEqual(link.name, "Max’s Mac & Co")
    }

    func testOtherLinksAreRefused() {
        XCTAssertNil(PairingLink(url: "https://example.com/?address=1.2.3.4:1&code=000000"))
        XCTAssertNil(PairingLink(url: "shellrunner://pair?address=100.1.2.3:47615&code=12"))
        XCTAssertNil(PairingLink(url: "shellrunner://pair?code=123456"))
    }
}

final class ChatBlockTests: XCTestCase {
    func testCodeAndTablesAreTheirOwnBlocks() {
        let blocks = ChatBlock.parse("Look:\n```swift\nlet a = 1\n\nlet b = 2\n```\n| a | b |\n|---|---|\n| 1 | 2 |\nDone.")
        XCTAssertEqual(blocks, [
            .text("Look:"),
            .code("let a = 1\n\nlet b = 2"),
            .table("| a | b |\n|---|---|\n| 1 | 2 |"),
            .text("Done."),
        ])
    }

    func testAnUnclosedFenceIsStillCode() {
        XCTAssertEqual(ChatBlock.parse("```\nx"), [.code("x")])
    }

    func testEmptyText() {
        XCTAssertEqual(ChatBlock.parse(" \n "), [])
    }
}

final class PushTests: XCTestCase {
    func testContentOnlyThePhoneCanRead() throws {
        let key = PushCrypto.newKey()
        let content = PushContent(computerId: "a1", computer: "Mac", workspace: "api", tab: "p-1", event: .question)
        let sealed = try PushCrypto.seal(content, key: key)
        XCTAssertFalse(sealed.contains("api"))
        XCTAssertEqual(try PushCrypto.open(sealed, key: key), content)
        XCTAssertThrowsError(try PushCrypto.open(sealed, key: PushCrypto.newKey()))
    }

    func testTheShownText() {
        let content = PushContent(computerId: "a1", computer: "Mac", workspace: "api", tab: "p-1", event: .done)
        XCTAssertEqual(content.title, "Mac · api")
        XCTAssertEqual(content.body, "The agent is done")
        XCTAssertEqual(PushContent.hidden, "An agent needs you")
    }
}

/// The rules of `src/domain/limits.ts`, which the sidebar uses.
final class LimitTests: XCTestCase {
    func testLevels() {
        XCTAssertEqual([0, 49, 50, 84, 85, 100].map(LimitLevel.init(percent:)), [.ok, .ok, .warn, .warn, .danger, .danger])
    }

    func testSegments() {
        XCTAssertEqual([-3, 0, 12, 57, 100, 140].map(LimitText.segments(percent:)), [0, 0, 1, 6, 10, 10])
    }

    func testWhenALimitResets() {
        let now = Date(timeIntervalSince1970: 1_800_000_000)
        let iso = { (seconds: TimeInterval) in ISO8601DateFormatter().string(from: now.addingTimeInterval(seconds)) }
        XCTAssertEqual(LimitText.resetIn(nil, now: now), "")
        XCTAssertEqual(LimitText.resetIn(iso(-5), now: now), "soon")
        XCTAssertEqual(LimitText.resetIn(iso(9 * 60), now: now), "9m")
        XCTAssertEqual(LimitText.resetIn(iso(3 * 3600 + 5 * 60), now: now), "3h 5m")
        XCTAssertEqual(LimitText.resetIn(iso(2 * 86400 + 3600), now: now), "2d 1h")
        XCTAssertEqual(LimitText.resetIn("2027-01-15T08:09:00.123456+00:00", now: now), "9m")
    }

    func testHowOldAValueIs() {
        let now = Date(timeIntervalSince1970: 1_800_000_000)
        let ago = { (seconds: Double) in LimitText.ago((1_800_000_000 - seconds) * 1000, now: now) }
        XCTAssertEqual(LimitText.ago(nil, now: now), "")
        XCTAssertEqual([ago(30), ago(5 * 60), ago(3 * 3600)], ["just now", "5 min ago", "3 h ago"])
    }
}

final class AccountLineTests: XCTestCase {
    let now = Date(timeIntervalSince1970: 1_800_000_000)

    private func snapshot(_ name: String, used: Int, fetched: Int, resets: String = "2027-01-20T08:00:00+00:00", hidden: Bool = false) throws -> Snapshot {
        try JSONDecoder().decode(Snapshot.self, from: Data("""
            {"workspaces": [], "tabs": {},
             "accounts": [{"id": ".claude", "name": "\(name)", "kind": "claude", "hidden": \(hidden)}],
             "usage": {".claude": {"fetchedAt": \(fetched), "sevenDay": {"utilization": \(used), "resetsAt": "\(resets)"}}}}
            """.utf8))
    }

    func testASharedAccountIsListedOnceWithItsNewestValues() throws {
        let lines = AccountLine.merged(
            [("a", try snapshot("Claude 1", used: 40, fetched: 1)), ("b", try snapshot("Claude 1", used: 90, fetched: 2))], now: now)
        XCTAssertEqual(lines.map(\.computer), ["b"])
        XCTAssertEqual(lines[0].near, ["7d 90%"])
    }

    func testDifferentAccountsStayApartAndHiddenOnesAreLeftOut() throws {
        let lines = AccountLine.merged(
            [
                ("a", try snapshot("Claude 1", used: 10, fetched: 1)),
                ("b", try snapshot("Claude 1", used: 10, fetched: 1, resets: "2027-01-22T08:00:00+00:00")),
                ("c", try snapshot("Claude 2", used: 10, fetched: 1, hidden: true)),
            ], now: now)
        XCTAssertEqual(lines.map(\.computer), ["a", "b"])
        XCTAssertEqual(lines[0].near, [])
        XCTAssertNil(lines[0].tight)
    }

    func testForecastAndAgeAsTheDesktopWritesThem() {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        let text = { (level: String, at: Double?) in
            LimitText.forecast(Forecast(text: "", at: at, level: level), now: self.now, calendar: calendar)
        }
        XCTAssertEqual(text("green", nil), "lasts to reset")
        XCTAssertEqual(text("red", nil), "limit hit")
        XCTAssertEqual(text("amber", 1_800_000_600), "limit at 08:10")
        XCTAssertEqual(text("amber", 1_800_086_400), "limit Sat 08:00")
        let ages = [0.0, 300, 7200, 200_000].map { LimitText.age(1_800_000_000 - $0, now: now) }
        XCTAssertEqual(ages, ["now", "5m", "2h", "2d"])
    }
}

final class NewTerminalTests: XCTestCase {
    func testOldFolderOverridesAreRemovedEvenForOfflineComputers() throws {
        let suite = UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        defaults.set("/old", forKey: "folder.atlas")
        defaults.set("/other", forKey: "folder.studio")
        defaults.set(true, forKey: "unrelated")
        NewTerminal.removeOldFolders(from: defaults)
        XCTAssertNil(defaults.string(forKey: "folder.atlas"))
        XCTAssertNil(defaults.string(forKey: "folder.studio"))
        XCTAssertTrue(defaults.bool(forKey: "unrelated"))
    }

    func testWhereANewTerminalOpens() {
        XCTAssertEqual(NewTerminal(chosen: nil, online: []), .unreachable)
        XCTAssertEqual(NewTerminal(chosen: nil, online: ["a"]), .open("a"))
        XCTAssertEqual(NewTerminal(chosen: nil, online: ["a", "b"]), .ask)
        XCTAssertEqual(NewTerminal(chosen: "b", online: ["a", "b"]), .open("b"))
        XCTAssertEqual(NewTerminal(chosen: "c", online: ["a", "b"]), .ask)
    }
}

final class FormerStateDecodingTests: XCTestCase {
    func testMainIsARoleAndNotAName() throws {
        let data = #"""
            {"workspaces":[],"tabs":{},"accounts":[],"usage":{},"companions":[
              {"id":"m","name":"Rio","main":true,"color":"#66d9b3","shape":"ears","role":"","scope":"","tab":"a"},
              {"id":"p","name":"Kora","main":false,"color":"#e8c26a","shape":"dome","role":"","scope":"","project":"C:\\code\\api","tab":"b"}]}
            """#
        let snapshot = try JSONDecoder().decode(Snapshot.self, from: Data(data.utf8))
        XCTAssertEqual(snapshot.companion(for: "a")?.title, "Main companion")
        XCTAssertEqual(snapshot.companion(for: "b")?.title, "api")
        XCTAssertNil(snapshot.companion(for: "c"))
    }

    func testAComputerWithAnEarlierVersionStillDecodes() throws {
        let sent = #"""
            {"workspaces": [], "tabs": {}, "accounts": [], "usage": {},
             "approvals": [{"id": "A1", "state": "open"}], "record": [{"x": 1}],
             "chef": {"on": true, "approvals": []}}
            """#
        let snapshot = try JSONDecoder().decode(Snapshot.self, from: Data(sent.utf8))
        XCTAssertTrue(snapshot.workspaces.isEmpty)
        XCTAssertTrue(snapshot.held.isEmpty)
    }

    func testACallThatCannotBeShownInFullIsLeftOut() throws {
        let sent = #"""
            {"workspaces": [], "tabs": {}, "accounts": [], "usage": {}, "calls": [
              {"id": "a", "tab": "p-1", "workspace": "api", "kind": "prompt", "tool": "Bash", "call": "git push",
               "cut": false, "cwd": "/w", "about": "", "reason": "", "at": 1.5, "future": 5},
              {"id": "b", "kind": "blocked", "tool": "Bash"}, "junk"]}
            """#
        let snapshot = try JSONDecoder().decode(Snapshot.self, from: Data(sent.utf8))
        XCTAssertEqual(snapshot.held.map(\.id), ["a"])
        XCTAssertTrue(snapshot.held[0].isPrompt)
    }
}

final class WorkTests: XCTestCase {
    func testDelegationIsScopedToTheComputerAndProjectWorkUsesRepositoryIdentity() throws {
        let data = #"""
            {"tasks":[
              {"key":"t1","title":"Startup","state":"done","from":"main","unread":true},
              {"key":"@b/t1","title":"Other","state":"working","computer":"Studio","from":"main","repository":"Demo/API"},
              {"key":"t3","title":"Reply","state":"needs you","folder":"/code/api","question":{"text":"Continue?"}}],
             "pulls":[{"number":1,"title":"Fix","repository":"Demo/API","url":"https://example.org/pull/1","status":"fix"}],
             "issues":[{"number":2,"title":"Question","repo":"demo/api","url":"https://example.org/issues/2","blockedBy":["#3"]}],
             "merged":[]}
            """#
        let work = try JSONDecoder().decode(Work.self, from: Data(data.utf8))
        let main = Companion(id: "a", name: "Rio", role: "", scope: "", shape: "dome", color: "#e8c26a", main: true, tab: "main")
        let project = Companion(id: "b", name: "Finn", role: "", scope: "", shape: "cuboid", color: "#7cb7ff",
            main: false, project: "/code/api", repo: "demo/api", tab: "other")
        XCTAssertEqual(work.tasks.filter { $0.belongs(to: main) }.map(\.key), ["t1"])
        XCTAssertEqual(work.tasks.filter { $0.belongs(to: project) }.map(\.key), ["@b/t1", "t3"])
        XCTAssertEqual(work.tasks.map(\.status), ["Ready for look", "Running", "Needs answer"])
        XCTAssertEqual(work.pulls.first?.label, "Needs a fix")
        XCTAssertEqual(work.issues.first?.blockedBy, ["#3"])
    }
}
