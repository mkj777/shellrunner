import Foundation
import Network

public enum HostError: Error, Equatable, LocalizedError {
    case unreachable, outdated, badCode, notPaired, removed, computerLeft, agentRunning
    case host(String)

    init(message: String) {
        self =
            if message.contains("different versions") {
                .outdated
            } else if message.hasPrefix("This pairing code") {
                .badCode
            } else if message == "This device is not paired" {
                .notPaired
            } else if message == "This device was removed from the group" {
                .removed
            } else if message == "This computer left the group" {
                .computerLeft
            } else if message.hasPrefix("agent_running") {
                .agentRunning
            } else {
                .host(message)
            }
    }

    public var errorDescription: String? {
        switch self {
        case .unreachable:
            "No computer can be reached. Tailscale has to be on and signed in to the same account as the computers."
        case .outdated: "This app and the computer speak different versions: update shellrunner on both."
        case .badCode: "This pairing code does not work (any more)."
        case .notPaired: "This device is not paired."
        case .removed: "This device was removed from the group."
        case .computerLeft: "This computer left the group."
        case .agentRunning: "An agent is still running there."
        case .host(let message): message
        }
    }
}

/// One WebSocket to a session host.
///
/// Network.framework is used because App Transport Security refuses `URLSession` a plain
/// WebSocket, while Tailscale already encrypts the way.
@MainActor
final class HostClient {
    private let connection: NWConnection
    private var waiting: [Int: CheckedContinuation<Data, Error>] = [:]
    private var opening: CheckedContinuation<Void, Error>?
    private var next = 0
    private var heard = Date()
    private var watch: Task<Void, Never>?
    private var closed = false

    /// An event's name and the whole message.
    var onEvent: (String, Data) -> Void = { _, _ in }
    var onClose: () -> Void = {}

    init(address: String) throws {
        guard let url = URL(string: "ws://\(address)/") else { throw HostError.unreachable }
        let socket = NWProtocolWebSocket.Options()
        socket.autoReplyPing = true
        socket.maximumMessageSize = 16 * 1024 * 1024
        let parameters = NWParameters.tcp
        parameters.defaultProtocolStack.applicationProtocols.insert(socket, at: 0)
        connection = NWConnection(to: .url(url), using: parameters)
    }

    func open(within: Duration = .seconds(5)) async throws {
        let timeout = Task { [weak self] in
            try await Task.sleep(for: within)
            self?.close()
        }
        defer { timeout.cancel() }
        try await withCheckedThrowingContinuation { continuation in
            opening = continuation
            connection.stateUpdateHandler = { [weak self] state in
                MainActor.assumeIsolated { self?.changed(state) }
            }
            connection.start(queue: .main)
        }
    }

    private func changed(_ state: NWConnection.State) {
        switch state {
        case .ready:
            opening?.resume()
            opening = nil
            heard = Date()
            receive()
            watchSilence()
        case .waiting, .failed, .cancelled:
            // Once open, `receive` sees the end after the last message.
            if opening != nil { close() }
        default:
            break
        }
    }

    /// A host pings every two seconds; a silent one is gone.
    private func watchSilence() {
        watch = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(1))
                guard let self else { return }
                if Date().timeIntervalSince(heard) > 8 { close() }
            }
        }
    }

    private func receive() {
        connection.receiveMessage { [weak self] data, context, _, error in
            MainActor.assumeIsolated {
                guard let self, !self.closed else { return }
                let metadata = context?.protocolMetadata(definition: NWProtocolWebSocket.definition)
                let opcode = (metadata as? NWProtocolWebSocket.Metadata)?.opcode
                self.heard = Date()
                if opcode == .text, let data { self.take(data) }
                if error != nil || opcode == .close || context == nil { return self.close() }
                self.receive()
            }
        }
    }

    private func take(_ data: Data) {
        guard let message = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return }
        if let id = message["id"] as? Int {
            waiting.removeValue(forKey: id)?.resume(returning: data)
        } else if let event = message["event"] as? String {
            onEvent(event, data)
        }
    }

    /// The `ok` of the answer, as JSON.
    @discardableResult
    func request(_ method: String, _ params: [String: Any] = [:]) async throws -> Data {
        guard !closed else { throw HostError.unreachable }
        next += 1
        let id = next
        let body = try JSONSerialization.data(withJSONObject: ["id": id, "method": method, "params": params])
        let timeout = Task { [weak self] in
            try await Task.sleep(for: .seconds(20))
            self?.waiting.removeValue(forKey: id)?.resume(throwing: HostError.unreachable)
        }
        defer { timeout.cancel() }
        let answer: Data = try await withCheckedThrowingContinuation { continuation in
            waiting[id] = continuation
            let text = NWProtocolWebSocket.Metadata(opcode: .text)
            connection.send(
                content: body, contentContext: .init(identifier: "request", metadata: [text]),
                completion: .idempotent)
        }
        let message = try JSONSerialization.jsonObject(with: answer) as? [String: Any]
        if let error = message?["error"] as? String { throw HostError(message: error) }
        return try JSONSerialization.data(withJSONObject: message?["ok"] ?? NSNull(), options: .fragmentsAllowed)
    }

    func close() {
        guard !closed else { return }
        closed = true
        watch?.cancel()
        connection.stateUpdateHandler = nil
        connection.cancel()
        opening?.resume(throwing: HostError.unreachable)
        opening = nil
        waiting.values.forEach { $0.resume(throwing: HostError.unreachable) }
        waiting = [:]
        onClose()
    }
}
