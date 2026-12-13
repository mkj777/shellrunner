import Foundation
import Security
import ShellrunnerKit

/// The key of the notification content, shared between the app and its extension.
enum PushKey {
    private static var query: [String: Any] {
        let prefix = Bundle.main.object(forInfoDictionaryKey: "AppIdentifierPrefix") as? String ?? ""
        return [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "dev.shellrunner.push",
            kSecAttrAccessGroup as String: "\(prefix)dev.shellrunner.shared",
        ]
    }

    static func load() -> Data? {
        var query = query
        query[kSecReturnData as String] = true
        var item: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &item) == errSecSuccess else { return nil }
        return item as? Data
    }

    static func createIfMissing() {
        guard load() == nil else { return }
        var item = query
        item[kSecValueData as String] = PushCrypto.newKey()
        item[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        SecItemAdd(item as CFDictionary, nil)
    }
}
