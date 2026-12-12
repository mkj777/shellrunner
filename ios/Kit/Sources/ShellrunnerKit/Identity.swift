import CryptoKit
import Foundation

extension Data {
    var hex: String { map { String(format: "%02x", $0) }.joined() }

    init?(hex: String) {
        guard hex.utf8.count % 2 == 0 else { return nil }
        var bytes: [UInt8] = []
        var rest = Substring(hex)
        while !rest.isEmpty {
            guard let byte = UInt8(rest.prefix(2), radix: 16) else { return nil }
            bytes.append(byte)
            rest = rest.dropFirst(2)
        }
        self.init(bytes)
    }
}

/// A device's key pair; the texts it signs match `identity.rs` of the host.
public struct Identity: Sendable {
    private let privateKey: Curve25519.Signing.PrivateKey

    public init() { privateKey = .init() }

    public init?(secret: String) {
        guard let raw = Data(hex: secret), let key = try? Curve25519.Signing.PrivateKey(rawRepresentation: raw)
        else { return nil }
        privateKey = key
    }

    public var secret: String { privateKey.rawRepresentation.hex }
    public var key: String { privateKey.publicKey.rawRepresentation.hex }
    public var id: String { Self.id(of: key) }

    public static func id(of key: String) -> String {
        Data(SHA256.hash(data: Data(key.utf8)).prefix(8)).hex
    }

    public func sign(_ message: String) -> String {
        (try? privateKey.signature(for: Data(message.utf8)).hex) ?? ""
    }

    public static func verify(key: String, message: String, signature: String) -> Bool {
        guard let raw = Data(hex: key), let signature = Data(hex: signature),
            let key = try? Curve25519.Signing.PublicKey(rawRepresentation: raw)
        else { return false }
        return key.isValidSignature(signature, for: Data(message.utf8))
    }

    public static func greeting(server: String, id: String, nonce: String) -> String {
        "shellrunner-hello\n\(server)\n\(id)\n\(nonce)"
    }

    public static func entry(id: String, kind: String, key: String, rev: Int, address: String, name: String) -> String {
        "shellrunner-member\n\(id)\n\(kind)\n\(key)\n\(rev)\n\(address)\n\(name)"
    }
}

/// One device of the group, signed by that device.
public struct Member: Codable, Equatable, Sendable, Identifiable {
    public var id: String
    public var name: String
    public var kind: String
    public var address: String
    public var key: String
    public var rev: Int
    public var sig: String

    public var isComputer: Bool { kind == "computer" }

    var signedText: String {
        Identity.entry(id: id, kind: kind, key: key, rev: rev, address: address, name: name)
    }

    var isGenuine: Bool {
        id == Identity.id(of: key) && Identity.verify(key: key, message: signedText, signature: sig)
    }

    public static func phone(_ identity: Identity, name: String) -> Member {
        let clean = name.unicodeScalars.filter { !CharacterSet.controlCharacters.contains($0) }
        var member = Member(
            id: identity.id, name: String(String.UnicodeScalarView(clean.prefix(60))),
            kind: "phone", address: "", key: identity.key, rev: 1, sig: "")
        member.sig = identity.sign(member.signedText)
        return member
    }
}
