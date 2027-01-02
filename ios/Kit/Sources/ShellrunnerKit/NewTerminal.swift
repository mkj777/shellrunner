import Foundation

/// Where "New workspace" opens its terminal.
public enum NewTerminal: Equatable, Sendable {
    case open(String)
    case ask
    case unreachable

    public init(chosen: String?, online: [String]) {
        if let chosen, online.contains(chosen) {
            self = .open(chosen)
        } else if online.count > 1 {
            self = .ask
        } else if let only = online.first {
            self = .open(only)
        } else {
            self = .unreachable
        }
    }
}

extension NewTerminal {
    public static func removeOldFolders(from defaults: UserDefaults = .standard) {
        for key in defaults.dictionaryRepresentation().keys where key.hasPrefix("folder.") {
            defaults.removeObject(forKey: key)
        }
    }
}
