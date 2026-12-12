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

    func testATypedCodeWithTheAddressOfTheComputer() throws {
        let link = try XCTUnwrap(PairingLink(address: " 100.1.2.3 ", code: "012 345"))
        XCTAssertEqual(link.address, "100.1.2.3:47615")
        XCTAssertEqual(link.code, "012345")
        XCTAssertEqual(PairingLink(address: "mac.tail.ts.net:9", code: "000000")?.address, "mac.tail.ts.net:9")
        XCTAssertNil(PairingLink(address: "", code: "000000"))
        XCTAssertNil(PairingLink(address: "100.1.2.3", code: "abcdef"))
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
