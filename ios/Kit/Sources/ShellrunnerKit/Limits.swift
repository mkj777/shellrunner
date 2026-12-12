import Foundation

public enum LimitLevel: Sendable {
    case ok, warn, danger

    public init(percent: Int) {
        self = percent >= 85 ? .danger : percent >= 50 ? .warn : .ok
    }
}

/// How a limit is written, as in the desktop sidebar.
public enum LimitText {
    public static let segmentCount = 20

    public static func segments(percent: Int) -> Int {
        Int((Double(min(100, max(0, percent))) / 100 * Double(segmentCount)).rounded())
    }

    private static func date(_ iso: String) -> Date? {
        // `ISO8601DateFormatter` takes no more than milliseconds.
        let plain = iso.replacingOccurrences(of: #"\.\d+"#, with: "", options: .regularExpression)
        return ISO8601DateFormatter().date(from: plain)
    }

    public static func resets(_ iso: String?, now: Date = Date()) -> String {
        guard let iso, let date = date(iso) else { return "" }
        let seconds = date.timeIntervalSince(now)
        guard seconds > 0 else { return "Resets soon" }
        let minutes = Int((seconds / 60).rounded())
        let (days, hours, rest) = (minutes / 1440, minutes % 1440 / 60, minutes % 60)
        if days > 0 { return "Resets in \(days) d \(hours) h" }
        if hours > 0 { return "Resets in \(hours) h \(rest) min" }
        return "Resets in \(rest) min"
    }

    /// `fetched` is in milliseconds, as the host sends it.
    public static func ago(_ fetched: Double?, now: Date = Date()) -> String {
        guard let fetched else { return "" }
        let minutes = Int((now.timeIntervalSince1970 - fetched / 1000) / 60)
        if minutes < 1 { return "just now" }
        return minutes < 60 ? "\(minutes) min ago" : "\(minutes / 60) h ago"
    }
}
