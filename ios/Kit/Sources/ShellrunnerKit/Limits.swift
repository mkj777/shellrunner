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
        let plain = iso.replacingOccurrences(of: #"\.\d+"#, with: "", options: .regularExpression)
        return ISO8601DateFormatter().date(from: plain)
    }

    /// How long until a window resets, as short as it gets.
    public static func resetIn(_ iso: String?, now: Date = Date()) -> String {
        guard let iso, let date = date(iso) else { return "" }
        let seconds = date.timeIntervalSince(now)
        guard seconds > 0 else { return "soon" }
        let minutes = Int((seconds / 60).rounded())
        let (days, hours, rest) = (minutes / 1440, minutes % 1440 / 60, minutes % 60)
        if days > 0 { return "\(days)d \(hours)h" }
        return hours > 0 ? "\(hours)h \(rest)m" : "\(rest)m"
    }

    public static func forecast(_ forecast: Forecast, now: Date = Date(), calendar: Calendar = .current) -> String {
        guard let at = forecast.at else { return forecast.level == "green" ? "lasts to reset" : "limit hit" }
        let moment = Date(timeIntervalSince1970: at)
        let format = DateFormatter()
        format.locale = Locale(identifier: "en_GB")
        format.timeZone = calendar.timeZone
        let today = calendar.isDate(moment, inSameDayAs: now)
        format.dateFormat = today ? "HH:mm" : "EEE HH:mm"
        return "limit \(today ? "at " : "")\(format.string(from: moment))"
    }

    /// How long ago a moment given in seconds was, as short as it gets.
    public static func age(_ at: Double, now: Date = Date()) -> String {
        let minutes = Int((now.timeIntervalSince1970 - at) / 60)
        if minutes < 1 { return "now" }
        if minutes < 60 { return "\(minutes)m" }
        return minutes < 1440 ? "\(minutes / 60)h" : "\(minutes / 1440)d"
    }

    /// `fetched` is in milliseconds, as the host sends it.
    public static func ago(_ fetched: Double?, now: Date = Date()) -> String {
        guard let fetched else { return "" }
        let minutes = Int((now.timeIntervalSince1970 - fetched / 1000) / 60)
        if minutes < 1 { return "just now" }
        return minutes < 60 ? "\(minutes) min ago" : "\(minutes / 60) h ago"
    }
}

/// An account once, whichever of the computers knows it.
public struct AccountLine: Identifiable, Equatable, Sendable {
    public var computer: String
    public var account: Account
    public var usage: Usage?

    public var id: String { "\(computer)/\(account.id)" }

    /// The windows that are nearly used up, as the closed limits say them.
    public var near: [String] {
        [("5h", usage?.fiveHour), ("7d", usage?.sevenDay), ("30d", usage?.monthly)].compactMap { label, window in
            let percent = Int((window?.utilization ?? 0).rounded())
            return LimitLevel(percent: percent) == .danger ? "\(label) \(percent)%" : nil
        }
    }

    /// Its forecast, unless that one is fine.
    public var tight: Forecast? { account.forecast.flatMap { $0.level == "green" ? nil : $0 } }

    /// Computers share accounts: same kind and name is one, unless their weeks end at different times.
    private func same(as other: AccountLine, now: Date) -> Bool {
        guard account.kind == other.account.kind, account.name == other.account.name else { return false }
        let ends = [usage, other.usage].map { usage in
            usage?.sevenDay?.resetsAt.map { LimitText.resetIn($0, now: now) }.flatMap { $0 == "soon" ? nil : $0 }
        }
        guard let one = ends[0], let two = ends[1] else { return true }
        return one == two
    }

    /// The accounts shown on any of the computers, each with its newest values.
    public static func merged(_ computers: [(id: String, snapshot: Snapshot)], now: Date = Date()) -> [AccountLine] {
        var lines: [AccountLine] = []
        for (computer, snapshot) in computers {
            for account in snapshot.accounts where !account.hidden {
                let line = AccountLine(computer: computer, account: account, usage: snapshot.usage[account.id])
                if let index = lines.firstIndex(where: { $0.same(as: line, now: now) }) {
                    if (line.usage?.fetchedAt ?? 0) > (lines[index].usage?.fetchedAt ?? 0) { lines[index] = line }
                } else {
                    lines.append(line)
                }
            }
        }
        return lines
    }
}
