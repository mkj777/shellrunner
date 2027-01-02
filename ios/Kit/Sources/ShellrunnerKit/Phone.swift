import Foundation
import Observation

public enum Key: String, Sendable, CaseIterable {
    case escape = "\u{1b}"
    case shiftTab = "\u{1b}[Z"
    case interrupt = "\u{3}"
    case enter = "\r"
    case up = "\u{1b}[A"
    case down = "\u{1b}[B"
}

public struct Computer: Identifiable, Equatable, Sendable {
    public var id: String
    public var name: String
    public var address: String
    public var online = false
    public var outdated = false
    public var snapshot: Snapshot?
}

public struct Invite: Sendable {
    public var address: String
    public var code: String
    public var url: String
}

/// The conversation of one terminal, kept up to date while it is read.
@MainActor @Observable
public final class Chat {
    public let computer: String
    public let tab: String
    public private(set) var items: [ChatItem] = []
    public private(set) var question: Question?
    public private(set) var busy = false
    public private(set) var pending: [String] = []
    public private(set) var runs: ChatRun?
    public private(set) var note: String?
    private weak var phone: Phone?

    init(_ phone: Phone, computer: String, tab: String) {
        self.phone = phone
        self.computer = computer
        self.tab = tab
    }

    func take(_ payload: ChatPayload) {
        pending = payload.sending ?? []
        runs = payload.runs
        items = payload.items
        question = payload.question
        busy = payload.busy
    }

    private func request(_ method: String, _ params: [String: Any]) async throws {
        guard let phone else { return }
        try await phone.request(computer, method, params.merging(["tab": tab]) { $1 })
    }

    public func send(_ text: String, asChat: Bool = false) async throws {
        note = nil
        try await request(asChat ? "chat.send" : "term.send", ["text": text])
    }

    public func set(_ options: [String: String]) async throws {
        try await request("chat.set", options)
    }

    public func fresh(_ id: String) async throws {
        try await request("chat.fresh", ["id": id])
    }

    func report(_ message: String) { note = message }
    public func press(_ key: Key) async throws { try await request("term.input", ["data": key.rawValue]) }
    public func choose(_ choice: Choice) async throws { try await request("term.input", ["data": choice.key]) }
}

/// The phone as a member of the group: one link to every computer.
@MainActor @Observable
public final class Phone {
    public internal(set) var work: [String: Work] = [:]
    public private(set) var computers: [Computer] = []
    /// Why the phone is out of its group, until the next join.
    public private(set) var notice: String?
    public var protocolVersion = 3

    private let store: SecretStore
    private let name: String
    private var saved: Saved?
    private var links: [String: Task<Void, Never>] = [:]
    private var clients: [String: HostClient] = [:]
    /// The chat read on each computer.
    private var chats: [String: Chat] = [:]
    private var running = false

    public init(store: SecretStore, name: String) {
        self.store = store
        self.name = name
        saved = store.load()
        show()
    }

    public var isJoined: Bool { saved != nil }
    public var memberId: String? { saved.flatMap { Identity(secret: $0.secret)?.id } }

    public var unreachableHint: String? {
        guard isJoined, !computers.contains(where: \.online) else { return nil }
        return HostError.unreachable.errorDescription
    }

    // MARK: Group

    public func join(_ link: PairingLink) async throws {
        let identity = Identity()
        let member = Member.phone(identity, name: name)
        let client = try HostClient(address: link.address)
        defer { client.close() }
        try await client.open()
        let entry = try JSONSerialization.jsonObject(with: JSONEncoder().encode(member))
        let answer = try await client.request(
            "hello", ["protocol": protocolVersion, "code": link.code, "member": entry])
        let roster = try JSONDecoder().decode(Joined.self, from: answer)
        var saved = Saved(secret: identity.secret, members: [], removed: roster.removed)
        saved.members = roster.members.filter { $0.isGenuine && $0.id != identity.id }
        // The address that just worked, also when the computer names another one.
        if let index = saved.members.firstIndex(where: { $0.id == roster.id }),
            saved.members[index].address.isEmpty
        {
            saved.members[index].address = link.address
        }
        try store.save(saved)
        self.saved = saved
        notice = nil
        show()
        start()
    }

    private struct Joined: Decodable {
        var id: String
        var members: [Member]
        var removed: [String]
    }

    public func leave() async throws {
        if let client = clients.values.first { _ = try? await client.request("group.leave", timeout: 3) }
        forget(nil)
    }

    public func invite() async throws -> Invite {
        guard let client = clients.values.first else { throw HostError.unreachable }
        struct Answer: Decodable { var address, code, url: String }
        let answer = try JSONDecoder().decode(Answer.self, from: try await client.request("group.invite"))
        return Invite(address: answer.address, code: answer.code, url: answer.url)
    }

    private func forget(_ why: HostError?) {
        stop()
        saved = nil
        store.clear()
        chats = [:]
        work = [:]
        computers = []
        notice = why?.errorDescription
    }

    private func learn(members: [Member], removed: [String]) {
        guard var next = saved, let me = memberId else { return }
        if removed.contains(me) { return forget(.removed) }
        next.removed = Array(Set(next.removed).union(removed)).sorted()
        for member in members where member.id != me && member.isGenuine {
            if let index = next.members.firstIndex(where: { $0.id == member.id }) {
                if member.rev > next.members[index].rev { next.members[index] = member }
            } else {
                next.members.append(member)
            }
        }
        next.members.removeAll { next.removed.contains($0.id) }
        guard next != saved else { return }
        saved = next
        try? store.save(next)
        show()
        if running { connect() }
    }

    private func drop(_ computer: String) {
        saved?.members.removeAll { $0.id == computer }
        if let saved { try? store.save(saved) }
        show()
        connect()
    }

    // MARK: Links

    private func show() {
        let members = saved?.members.filter(\.isComputer) ?? []
        computers = members.map { member in
            var computer = computers.first { $0.id == member.id }
                ?? Computer(id: member.id, name: member.name, address: member.address)
            computer.name = member.name
            computer.address = member.address
            return computer
        }
    }

    private func update(_ id: String, _ change: (inout Computer) -> Void) {
        guard let index = computers.firstIndex(where: { $0.id == id }) else { return }
        change(&computers[index])
    }

    public func start() {
        running = true
        connect()
    }

    /// Ends every link, as when the app goes to the background.
    public func stop() {
        running = false
        links.values.forEach { $0.cancel() }
        links = [:]
        clients.values.forEach { $0.close() }
        clients = [:]
        computers.indices.forEach { computers[$0].online = false }
    }

    /// Drops every connection and builds it anew, as after a network change.
    public func reconnect() {
        stop()
        start()
    }

    private func connect() {
        let wanted = Set(computers.map(\.id))
        for (id, task) in links where !wanted.contains(id) {
            task.cancel()
            links[id] = nil
            clients.removeValue(forKey: id)?.close()
        }
        for id in wanted where links[id] == nil {
            links[id] = Task { [weak self] in
                while !Task.isCancelled {
                    await self?.session(id)
                    try? await Task.sleep(for: .seconds(1))
                }
            }
        }
    }

    /// One connection, from hello until it breaks.
    private func session(_ id: String) async {
        guard let saved, let identity = Identity(secret: saved.secret),
            let address = computers.first(where: { $0.id == id })?.address,
            let client = try? HostClient(address: address)
        else { return }
        defer {
            client.close()
            if clients[id] === client {
                clients[id] = nil
                update(id) { $0.online = false }
            }
        }
        do {
            try await client.open()
            var auth: [String: Any] = ["protocol": protocolVersion, "id": identity.id, "to": id]
            struct Challenge: Decodable { var challenge: String }
            let asked = try JSONDecoder().decode(Challenge.self, from: try await client.request("hello", auth))
            auth["signature"] = identity.sign(
                Identity.greeting(server: id, id: identity.id, nonce: asked.challenge))
            let roster = try JSONDecoder().decode(Joined.self, from: try await client.request("hello", auth))
            try Task.checkCancellation()
            clients[id] = client
            learn(members: roster.members, removed: roster.removed)
            client.onEvent = { [weak self] event, data in self?.take(id, event, data) }
            let closed = AsyncStream<Void> { continuation in
                client.onClose = { continuation.finish() }
            }
            take(state: try await client.request("state"), from: id)
            update(id) {
                $0.online = true
                $0.outdated = false
            }
            if let chat = chats[id] { try await load(chat) }
            for await _ in closed {}
        } catch HostError.outdated {
            update(id) { $0.outdated = true }
            try? await Task.sleep(for: .seconds(30))
        } catch HostError.removed {
            forget(.removed)
        } catch HostError.computerLeft {
            drop(id)
        } catch {}
    }

    private struct Push<T: Decodable>: Decodable { var data: T }

    private func take(_ computer: String, _ event: String, _ message: Data) {
        switch event {
        case "work":
            if let push = try? JSONDecoder().decode(Push<Work>.self, from: message) {
                work[computer] = push.data
            }
        case "state":
            guard let push = try? JSONSerialization.jsonObject(with: message) as? [String: Any],
                let state = push["data"], let data = try? JSONSerialization.data(withJSONObject: state)
            else { return }
            take(state: data, from: computer)
        case "chat.note", "chat.unsent":
            struct Note: Decodable { let tab, text: String }
            if let note = try? JSONDecoder().decode(Push<Note>.self, from: message).data,
                chats[computer]?.tab == note.tab {
                chats[computer]?.report(event == "chat.unsent" ? "Not sent: \(note.text)" : note.text)
            }
        case "chat":
            guard let push = try? JSONDecoder().decode(Push<ChatPayload>.self, from: message) else { return }
            if chats[computer]?.tab == push.data.tab { chats[computer]?.take(push.data) }
        default:
            break
        }
    }

    private func take(state: Data, from computer: String) {
        struct Group: Decodable {
            struct Roster: Decodable {
                var members: [Member]
                var removed: [String]
            }
            var group: Roster?
        }
        if let snapshot = try? JSONDecoder().decode(Snapshot.self, from: state) {
            update(computer) { $0.snapshot = snapshot }
        }
        if let roster = (try? JSONDecoder().decode(Group.self, from: state))?.group {
            learn(members: roster.members, removed: roster.removed)
        }
    }

    /// The calls that wait on the computers that are online.
    public var heldCalls: [(computer: Computer, call: HeldCall)] {
        computers.filter(\.online).flatMap { computer in (computer.snapshot?.held ?? []).map { (computer, $0) } }
    }

    public func decide(_ computer: String, _ id: String, yes: Bool) async throws {
        try await request(computer, "calls.decide", ["id": id, "yes": yes])
        update(computer) { $0.snapshot?.calls?.drop(id) }
    }

    // MARK: Terminals

    @discardableResult
    func request(_ computer: String, _ method: String, _ params: [String: Any]) async throws -> Data {
        guard let client = clients[computer] else { throw HostError.unreachable }
        return try await client.request(method, params)
    }

    private func load(_ chat: Chat) async throws {
        let answer = try await request(chat.computer, "chat.get", ["tab": chat.tab])
        chat.take(try JSONDecoder().decode(ChatPayload.self, from: answer))
    }

    public func chat(_ computer: String, _ tab: String) async throws -> Chat {
        let chat = Chat(self, computer: computer, tab: tab)
        chats[computer] = chat
        try await load(chat)
        try await request(computer, "term.seen", ["tab": tab])
        return chat
    }

    private struct Placed: Decodable { var tab: String }

    public func newTab(on computer: String, workspace: String) async throws -> String {
        let answer = try await request(computer, "tab.new", ["workspace": workspace])
        return try JSONDecoder().decode(Placed.self, from: answer).tab
    }

    public func chatModels(_ computer: String) async throws -> [ChatModel] {
        struct Guide: Decodable { let models: [ChatModel] }
        let data = try await request(computer, "models.get", [:])
        return try JSONDecoder().decode(Guide.self, from: data).models.filter { $0.cli != nil && $0.blocked == nil }
    }

    public func refresh(_ computer: String) async throws {
        _ = try await request(computer, "usage.refresh", [:])
    }

    public func pin(_ computer: String, _ workspace: String, pinned: Bool) async throws {
        _ = try await request(computer, "workspace.pin", ["workspace": workspace, "pinned": pinned])
    }

    public func update(_ computer: String, companion: Companion) async throws {
        _ = try await request(computer, "companion.set", [
            "id": companion.id, "name": companion.name, "role": companion.role,
            "scope": companion.scope, "shape": companion.shape, "color": companion.color,
        ])
    }

    public func startChat(on computer: String, account: String, folder: String?) async throws -> String {
        var params = ["account": account]
        params["folder"] = folder
        let answer = try await request(computer, "chat.start", params)
        return try JSONDecoder().decode(Placed.self, from: answer).tab
    }

    public func newWorkspace(on computer: String) async throws -> String {
        let answer = try await request(computer, "workspace.create", [:])
        return try JSONDecoder().decode(Placed.self, from: answer).tab
    }

    public func closeTab(_ computer: String, _ tab: String, force: Bool) async throws {
        try await request(computer, "tab.close", ["tab": tab, "force": force])
    }

    public func closeWorkspace(_ computer: String, _ workspace: String, force: Bool) async throws {
        try await request(computer, "workspace.close", ["workspace": workspace, "force": force])
    }
}
