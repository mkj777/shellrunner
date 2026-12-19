import Foundation
import XCTest

/// The real session host of the debug build, with its own data and user folders.
final class TestHost: @unchecked Sendable {
    static let repo = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().appending(path: "../../../..").standardized
    static let binary = repo.appending(path: "src-tauri/target/debug/shellrunner")

    let root: URL
    private var process: Process?
    private var env: [String: String] = [:]
    var work: URL { root.appending(path: "work") }
    var data: URL { root.appending(path: "data") }

    init(port: Int? = nil, peers: String = "127.0.0.1:1") throws {
        root = URL(fileURLWithPath: "/tmp/sr-ios-\(UUID().uuidString.prefix(8))")
        for sub in ["data", "home/.claude", "home/.codex", "bin", "work"] {
            try FileManager.default.createDirectory(
                at: root.appending(path: sub), withIntermediateDirectories: true)
        }
        let claude = root.appending(path: "home/.claude")
        try #"{"claudeAiOauth":{"accessToken":"test-token","expiresAt":9999999999999,"subscriptionType":"max"}}"#
            .write(to: claude.appending(path: ".credentials.json"), atomically: true, encoding: .utf8)
        try "{}".write(to: claude.appending(path: ".claude.json"), atomically: true, encoding: .utf8)
        try #"{"tokens":{"access_token":"codex-token","account_id":"a"}}"#
            .write(to: root.appending(path: "home/.codex/auth.json"), atomically: true, encoding: .utf8)
        env = ProcessInfo.processInfo.environment
        for name in ["SHELLRUNNER_PANE", "SHELLRUNNER_BUS", "CLAUDE_CONFIG_DIR", "CODEX_HOME"] {
            env[name] = nil
        }
        env["PATH"] = root.appending(path: "bin").path + ":" + (env["PATH"] ?? "")
        env["SHELLRUNNER_DATA"] = data.path
        env["SHELLRUNNER_HOME"] = root.appending(path: "home").path
        env["SHELLRUNNER_NO_PROFILE"] = "1"
        env["SHELLRUNNER_TRUST_CLAIMED"] = "1"
        env["SHELLRUNNER_REMOTE_BIND"] = port.map { "127.0.0.1:\($0)" } ?? "127.0.0.1"
        env["SHELLRUNNER_PEERS"] = peers
        env["SHELLRUNNER_USAGE_URL"] = "http://127.0.0.1:1/"
        env["SHELLRUNNER_CODEX_USAGE_URL"] = "http://127.0.0.1:1/"
        try start()
    }

    func start() throws {
        let process = Process()
        process.executableURL = Self.binary
        process.arguments = ["host"]
        process.environment = env
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        try process.run()
        self.process = process
    }

    func kill() {
        process?.terminate()
        process?.waitUntilExit()
        process = nil
    }

    func stop() {
        _ = try? run(["quit"])
        kill()
        try? FileManager.default.removeItem(at: root)
    }

    @discardableResult
    func run(_ arguments: [String], input: String = "", extra: [String: String] = [:]) throws -> String {
        let process = Process()
        process.executableURL = Self.binary
        process.arguments = arguments
        process.environment = env.merging(extra) { $1 }
        let (stdin, stdout) = (Pipe(), Pipe())
        process.standardInput = stdin
        process.standardOutput = stdout
        process.standardError = FileHandle.nullDevice
        try process.run()
        stdin.fileHandleForWriting.write(Data(input.utf8))
        try stdin.fileHandleForWriting.close()
        let out = stdout.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        return String(decoding: out, as: UTF8.self)
    }

    /// Reports what the Claude Code hook of the terminal `tab` would.
    func hook(_ tab: String, _ event: [String: Any]) throws {
        let json = String(decoding: try JSONSerialization.data(withJSONObject: event), as: UTF8.self)
        try run(
            ["agent", "hook"], input: json,
            extra: ["SHELLRUNNER_PANE": tab, "SHELLRUNNER_BUS": data.appending(path: "bus-dev").path])
    }

    /// One request the way the computer's own window makes it.
    func local(_ method: String, _ params: [String: Any] = [:]) throws -> [String: Any] {
        let endpoint = try run(["endpoint"]).trimmingCharacters(in: .whitespacesAndNewlines)
        let deadline = Date().addingTimeInterval(15)
        while true {
            do {
                let socket = try LocalSocket(path: endpoint)
                _ = try socket.request(1, "hello", ["protocol": 3])
                return try socket.request(2, method, params)
            } catch {
                if Date() > deadline { throw error }
                Thread.sleep(forTimeInterval: 0.1)
            }
        }
    }
}

struct SocketError: Error { let text: String }

/// The framed Unix socket of a host.
final class LocalSocket {
    private let fd: Int32

    init(path: String) throws {
        fd = socket(AF_UNIX, SOCK_STREAM, 0)
        var address = sockaddr_un()
        address.sun_family = sa_family_t(AF_UNIX)
        let bytes = Array(path.utf8)
        guard bytes.count < MemoryLayout.size(ofValue: address.sun_path) else {
            throw SocketError(text: "path too long")
        }
        withUnsafeMutableBytes(of: &address.sun_path) { $0.copyBytes(from: bytes) }
        let size = socklen_t(MemoryLayout<sockaddr_un>.size)
        let ok = withUnsafePointer(to: &address) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { connect(fd, $0, size) }
        }
        guard ok == 0 else { throw SocketError(text: "no connection") }
    }

    deinit { close(fd) }

    private func read(_ count: Int) throws -> Data {
        var out = Data()
        var buffer = [UInt8](repeating: 0, count: 65536)
        while out.count < count {
            let got = recv(fd, &buffer, min(buffer.count, count - out.count), 0)
            guard got > 0 else { throw SocketError(text: "closed") }
            out.append(contentsOf: buffer[0..<got])
        }
        return out
    }

    func request(_ id: Int, _ method: String, _ params: [String: Any]) throws -> [String: Any] {
        var body = Data([0])
        body += try JSONSerialization.data(withJSONObject: ["id": id, "method": method, "params": params])
        var length = UInt32(body.count).littleEndian
        let frame = Data(bytes: &length, count: 4) + body
        _ = frame.withUnsafeBytes { send(fd, $0.baseAddress, frame.count, 0) }
        while true {
            let size = try read(4).withUnsafeBytes { UInt32(littleEndian: $0.loadUnaligned(as: UInt32.self)) }
            let incoming = try read(Int(size))
            guard incoming.first == 0,
                let value = try JSONSerialization.jsonObject(with: incoming.dropFirst()) as? [String: Any],
                value["id"] as? Int == id
            else { continue }
            if let error = value["error"] as? String { throw SocketError(text: error) }
            return value["ok"] as? [String: Any] ?? [:]
        }
    }
}

/// Waits until `check` holds.
@MainActor
func eventually(
    _ what: String, seconds: TimeInterval = 20, file: StaticString = #filePath, line: UInt = #line,
    _ check: () async throws -> Bool
) async throws {
    let deadline = Date().addingTimeInterval(seconds)
    while Date() < deadline {
        if try await check() { return }
        try await Task.sleep(for: .milliseconds(100))
    }
    XCTFail("Timed out waiting for \(what)", file: file, line: line)
    throw SocketError(text: what)
}
