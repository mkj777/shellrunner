import Foundation

public struct Companion: Decodable, Equatable, Sendable, Identifiable {
    public var id, name, role, scope, shape, color: String
    public var main: Bool
    public var project, repo, tab: String?

    public var title: String {
        if main { return "Main companion" }
        return project?.split(whereSeparator: { $0 == "/" || $0 == "\\" }).last.map(String.init) ?? role
    }
}

public struct PullRequest: Decodable, Equatable, Sendable {
    public var number: Int
    public var url: String
    public var draft: Bool
    public var over: String?

    public var status: String { over?.capitalized ?? (draft ? "Draft" : "Ready") }
}

public struct ChatModel: Decodable, Sendable, Identifiable {
    public var id, name, provider: String
    public var cli, blocked: String?
    public var efforts: [String]
}

public struct ChatRun: Decodable, Equatable, Sendable {
    public var provider: String
    public var model, effort, mode: String?
    public var modes: [String]
    public var waits: Bool
}

public struct Workspace: Decodable, Equatable, Sendable, Identifiable {
    public var id: String
    public var name: String
    public var account: String
    public var waiting: Int
    public var busy: Bool
    public var repos: [String]?
    /// When it was last worked in, in seconds.
    public var used: Double?
    public var pinned, task, opened: Bool?
    public var parent, startedBy: String?
    public var pullRequest: PullRequest?
    var root: Node

    /// Its tabs in the order the computer shows them.
    public var tabIds: [String] { root.tabs }

    indirect enum Node: Decodable, Equatable, Sendable {
        case pane([String])
        case split(Node, Node)

        private enum Keys: String, CodingKey { case type, tabs, a, b }

        init(from decoder: Decoder) throws {
            let box = try decoder.container(keyedBy: Keys.self)
            if try box.decode(String.self, forKey: .type) == "pane" {
                self = .pane(try box.decode([String].self, forKey: .tabs))
            } else {
                self = .split(try box.decode(Node.self, forKey: .a), try box.decode(Node.self, forKey: .b))
            }
        }

        var tabs: [String] {
            switch self {
            case .pane(let tabs): tabs
            case .split(let a, let b): a.tabs + b.tabs
            }
        }
    }
}

public struct Tab: Decodable, Equatable, Sendable {
    public var kind: String
    public var label: String
    public var cwd: String
    public var account: String
    public var agent: String?
    public var status: String?
    public var busy: Bool
    public var waiting: Bool
    public var size: [Int]?
}

public struct Account: Decodable, Equatable, Sendable, Identifiable {
    public var id: String
    public var name: String
    public var kind: String
    public var hidden: Bool
    public var subscription: String?
    public var forecast: Forecast?
}

public struct Window: Decodable, Equatable, Sendable {
    public var utilization: Double?
    public var resetsAt: String?
}

public struct Usage: Decodable, Equatable, Sendable {
    public var fiveHour: Window?
    public var sevenDay: Window?
    public var monthly: Window?
    public var fetchedAt: Double?
    public var plan: String?
    public var loading: Bool?
}

/// Whether an account's weekly limit lasts until it resets.
public struct Forecast: Decodable, Equatable, Sendable {
    public var text: String
    public var at: Double?
    public var level: String?
}

/// A tool call Claude Code holds: an open permission prompt or a block by auto mode.
public struct HeldCall: Decodable, Equatable, Sendable, Identifiable {
    public var id: String
    public var workspace: String
    public var kind: String
    public var tool: String
    /// The whole call, as it runs.
    public var call: String
    /// Too long to be shown in full; it can only be denied here.
    public var cut: Bool
    public var cwd: String
    /// What the agent says it is for.
    public var about: String
    /// Why auto mode blocked it.
    public var reason: String

    public var isPrompt: Bool { kind == "prompt" }
}

/// The calls of a computer without the ones this app cannot show in full.
struct HeldCalls: Decodable, Equatable, Sendable {
    var list: [HeldCall]

    private struct Entry: Decodable {
        var call: HeldCall?
        init(from decoder: Decoder) throws { call = try? HeldCall(from: decoder) }
    }

    init(from decoder: Decoder) throws {
        list = ((try? [Entry](from: decoder)) ?? []).compactMap(\.call)
    }

    mutating func drop(_ id: String) { list.removeAll { $0.id == id } }
}

/// Everything a computer shows.
public struct Snapshot: Decodable, Equatable, Sendable {
    public var workspaces: [Workspace]
    public var tabs: [String: Tab]
    public var accounts: [Account]
    public var usage: [String: Usage]
    public var companions: [Companion]?
    public var phoneChat, phoneWork: Bool?
    var calls: HeldCalls?

    public func companion(for tab: String) -> Companion? {
        companions?.first { $0.tab == tab }
    }

    /// The tool calls that wait for the user's yes or no.
    public var held: [HeldCall] { calls?.list ?? [] }

    public func workspace(of tab: String) -> Workspace? {
        workspaces.first { $0.tabIds.contains(tab) }
    }

    public func tabs(of workspace: String) -> [String] {
        workspaces.first { $0.id == workspace }?.tabIds ?? []
    }

    /// The folders its terminals are in, to open a new workspace in one.
    public var folders: [String] { Set(tabs.values.map(\.cwd).filter { !$0.isEmpty }).sorted() }
}

public struct ChatItem: Decodable, Equatable, Sendable {
    public enum Role: String, Decodable, Sendable {
        case user, agent, tool, output
    }
    public var role: Role
    public var text: String
    public var detail: String?
}

public struct Choice: Decodable, Equatable, Sendable {
    public var key: String
    public var label: String
    public var selected: Bool
}

public struct Question: Decodable, Equatable, Sendable {
    public var text: String
    public var choices: [Choice]
}

struct ChatPayload: Decodable {
    var tab: String
    var sending: [String]?
    var runs: ChatRun?
    var items: [ChatItem]
    var question: Question?
    var busy: Bool
}
