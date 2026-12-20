import Foundation

public struct Workspace: Decodable, Equatable, Sendable, Identifiable {
    public var id: String
    public var name: String
    public var account: String
    public var waiting: Int
    public var busy: Bool
    public var repos: [String]?
    /// When it was last worked in, in seconds.
    public var used: Double?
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
    public var error: String?
    public var loading: Bool?
}

/// Whether an account's weekly limit lasts until it resets.
public struct Forecast: Decodable, Equatable, Sendable {
    public var text: String
    public var at: Double?
    public var level: String?
}

/// Everything a computer shows.
public struct Snapshot: Decodable, Equatable, Sendable {
    public var workspaces: [Workspace]
    public var tabs: [String: Tab]
    public var accounts: [Account]
    public var usage: [String: Usage]
    /// What agents of the computer asked the user, open and decided.
    public var approvals: [Approval]

    private enum Keys: String, CodingKey { case workspaces, tabs, accounts, usage, approvals, chef }

    /// Computers with shellrunner 0.6 send their approvals inside `chef`.
    private struct Former: Decodable {
        var approvals: [Lossy<Approval>]?
    }

    public init(from decoder: Decoder) throws {
        let box = try decoder.container(keyedBy: Keys.self)
        workspaces = try box.decode([Workspace].self, forKey: .workspaces)
        tabs = try box.decode([String: Tab].self, forKey: .tabs)
        accounts = try box.decode([Account].self, forKey: .accounts)
        usage = try box.decode([String: Usage].self, forKey: .usage)
        let listed = (try? box.decode([Lossy<Approval>].self, forKey: .approvals))
            ?? (try? box.decode(Former.self, forKey: .chef))?.approvals
            ?? []
        approvals = listed.compactMap(\.value)
    }

    /// The approvals that wait for a decision.
    public var open: [Approval] { approvals.filter { $0.state == Approval.open } }

    public func workspace(of tab: String) -> Workspace? {
        workspaces.first { $0.tabIds.contains(tab) }
    }

    public func tabs(of workspace: String) -> [String] {
        workspaces.first { $0.id == workspace }?.tabIds ?? []
    }

    /// The folders its terminals are in, to open a new workspace in one.
    public var folders: [String] { Set(tabs.values.map(\.cwd).filter { !$0.isEmpty }).sorted() }
}

/// An element that is skipped when it does not decode.
struct Lossy<T: Decodable>: Decodable {
    var value: T?
    init(from decoder: Decoder) throws { value = try? T(from: decoder) }
}

/// A request of an agent for something it may not do by itself.
public struct Approval: Decodable, Equatable, Sendable, Identifiable {
    public static let open = "open"

    public var id: String
    public var agent: String
    public var workspace: String
    public var project: String
    public var action: String
    /// Exactly as the agent will run them.
    public var commands: [String]
    public var reason: String
    public var ci: String?
    public var at: Double
    /// `open`, `approved`, `denied`, `done`, or what a newer computer adds.
    public var state: String
    public var by: String?
    public var decided: Double?
    public var note: String?

    public init(
        id: String, agent: String = "", workspace: String = "", project: String = "", action: String = "",
        commands: [String] = [], reason: String = "", ci: String? = nil, at: Double = 0,
        state: String = Approval.open, by: String? = nil, decided: Double? = nil, note: String? = nil
    ) {
        self.id = id
        self.agent = agent
        self.workspace = workspace
        self.project = project
        self.action = action
        self.commands = commands
        self.reason = reason
        self.ci = ci
        self.at = at
        self.state = state
        self.by = by
        self.decided = decided
        self.note = note
    }

    private enum Keys: String, CodingKey {
        case id, agent, workspace, project, action, commands, reason, ci, at, state, by, decided, note
    }

    public init(from decoder: Decoder) throws {
        let box = try decoder.container(keyedBy: Keys.self)
        id = try box.decode(String.self, forKey: .id)
        agent = (try? box.decode(String.self, forKey: .agent)) ?? ""
        workspace = (try? box.decode(String.self, forKey: .workspace)) ?? ""
        project = (try? box.decode(String.self, forKey: .project)) ?? ""
        action = (try? box.decode(String.self, forKey: .action)) ?? ""
        commands = (try? box.decode([String].self, forKey: .commands)) ?? []
        reason = (try? box.decode(String.self, forKey: .reason)) ?? ""
        ci = try? box.decodeIfPresent(String.self, forKey: .ci)
        at = (try? box.decode(Double.self, forKey: .at)) ?? 0
        state = (try? box.decode(String.self, forKey: .state)) ?? ""
        by = try? box.decodeIfPresent(String.self, forKey: .by)
        decided = try? box.decodeIfPresent(Double.self, forKey: .decided)
        note = try? box.decodeIfPresent(String.self, forKey: .note)
    }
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
    var items: [ChatItem]
    var question: Question?
    var busy: Bool
}
