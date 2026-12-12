import CryptoKit
import Foundation

/// A chat of a computer, by the computer's member id.
public struct ChatRoute: Hashable, Sendable {
    public var computer: String
    public var tab: String

    public init(computer: String, tab: String) {
        self.computer = computer
        self.tab = tab
    }
}

public enum PushEvent: String, Codable, Sendable {
    case done, question, limit
}

/// What a notification says; it never holds message text, a command or a path.
public struct PushContent: Codable, Equatable, Sendable {
    public static let hidden = "An agent needs you"

    /// The member id, which finds the chat; `computer` is the name that is shown.
    public var computerId: String
    public var computer: String
    public var workspace: String
    public var tab: String
    public var event: PushEvent

    public init(computerId: String, computer: String, workspace: String, tab: String, event: PushEvent) {
        self.computerId = computerId
        self.computer = computer
        self.workspace = workspace
        self.tab = tab
        self.event = event
    }

    public var route: ChatRoute { ChatRoute(computer: computerId, tab: tab) }

    public var title: String { "\(computer) · \(workspace)" }

    public var body: String {
        switch event {
        case .done: "The agent is done"
        case .question: "The agent asks a question"
        case .limit: "The agent hit a limit"
        }
    }
}

/// AES-256-GCM with a key that only the phone and its computers have.
public enum PushCrypto {
    public static func newKey() -> Data {
        SymmetricKey(size: .bits256).withUnsafeBytes { Data($0) }
    }

    public static func seal(_ content: PushContent, key: Data) throws -> String {
        let box = try AES.GCM.seal(JSONEncoder().encode(content), using: SymmetricKey(data: key))
        guard let combined = box.combined else { throw CryptoKitError.incorrectParameterSize }
        return combined.base64EncodedString()
    }

    public static func open(_ sealed: String, key: Data) throws -> PushContent {
        guard let data = Data(base64Encoded: sealed) else { throw CryptoKitError.incorrectParameterSize }
        let plain = try AES.GCM.open(AES.GCM.SealedBox(combined: data), using: SymmetricKey(data: key))
        return try JSONDecoder().decode(PushContent.self, from: plain)
    }
}
