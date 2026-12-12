import Foundation
import Security

/// What the phone keeps between starts.
public struct Saved: Codable, Equatable, Sendable {
    public var secret: String
    public var members: [Member]
    public var removed: [String] = []
    public var muted: [String] = []
}

public protocol SecretStore: Sendable {
    func load() -> Saved?
    func save(_ saved: Saved) throws
    func clear()
}

public final class MemoryStore: SecretStore, @unchecked Sendable {
    private var saved: Saved?
    public init() {}
    public func load() -> Saved? { saved }
    public func save(_ saved: Saved) { self.saved = saved }
    public func clear() { saved = nil }
}

public struct KeychainError: LocalizedError {
    let status: OSStatus
    public var errorDescription: String? { "The Keychain refused (\(status))" }
}

/// The Keychain item of this device only; it stays out of backups to other devices.
public struct KeychainStore: SecretStore {
    private let service: String

    public init(service: String = "com.kielholz.shellrunner.group") { self.service = service }

    private var query: [String: Any] {
        [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service]
    }

    public func load() -> Saved? {
        var query = query
        query[kSecReturnData as String] = true
        var item: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &item) == errSecSuccess, let data = item as? Data
        else { return nil }
        return try? JSONDecoder().decode(Saved.self, from: data)
    }

    public func save(_ saved: Saved) throws {
        let data = try JSONEncoder().encode(saved)
        let update = [kSecValueData as String: data] as CFDictionary
        var status = SecItemUpdate(query as CFDictionary, update)
        if status == errSecItemNotFound {
            var item = query
            item[kSecValueData as String] = data
            item[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
            status = SecItemAdd(item as CFDictionary, nil)
        }
        guard status == errSecSuccess else { throw KeychainError(status: status) }
    }

    public func clear() { SecItemDelete(query as CFDictionary) }
}
