import ShellrunnerKit
import SwiftUI

extension LimitLevel {
    var color: Color {
        switch self {
        case .ok: Theme.ok
        case .warn: Theme.warn
        case .danger: Theme.danger
        }
    }
}

/// One account as the desktop sidebar shows it; a tap asks for new values.
struct AccountLimits: View {
    var account: Account
    var usage: Usage?
    var refresh: () -> Void

    private var meta: String {
        usage?.loading == true && usage?.fetchedAt == nil ? "loading…" : LimitText.ago(usage?.fetchedAt)
    }

    private var monthlyOnly: Bool {
        usage?.monthly != nil && usage?.fiveHour == nil && usage?.sevenDay == nil
    }

    var body: some View {
        Button(action: refresh) {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 8) {
                    ProviderIcon(provider: account.kind)
                    Text(account.name).font(Theme.Text.base.weight(.semibold))
                    if let plan = usage?.plan ?? account.subscription {
                        Text(plan.capitalized).font(Theme.Text.xs).foregroundStyle(Theme.muted)
                    }
                    Spacer()
                    Text(meta).font(Theme.Text.micro).foregroundStyle(Theme.faint)
                }
                if !monthlyOnly {
                    limit("5h", usage?.fiveHour)
                    limit("7d", usage?.sevenDay)
                }
                if let monthly = usage?.monthly { limit("30d", monthly) }
            }
            .opacity(usage?.loading == true ? 0.7 : 1)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private func limit(_ label: String, _ window: Window?) -> some View {
        let percent = window?.utilization.map { Int($0.rounded()) }
        let level = LimitLevel(percent: percent ?? 0)
        return VStack(spacing: 4) {
            HStack(spacing: 8) {
                Text(label).foregroundStyle(Theme.muted).frame(width: 28, alignment: .leading)
                Text(percent.map { "\($0)%" } ?? "–").fontWeight(.bold)
                    .foregroundStyle(percent == nil ? Theme.muted : level == .ok ? Theme.ink : level.color)
                Spacer()
                if percent != nil { Text(LimitText.resets(window?.resetsAt)).foregroundStyle(Theme.muted) }
            }
            .font(Theme.Text.xs)
            Runway(filled: LimitText.segments(percent: percent ?? 0), color: level.color)
                .accessibilityHidden(true)
        }
    }
}

/// How much of a limit is used, in twenty steps.
private struct Runway: View {
    var filled: Int
    var color: Color

    var body: some View {
        HStack(spacing: 2) {
            ForEach(0..<LimitText.segmentCount, id: \.self) { step in
                Rectangle().fill(step < filled ? color : Theme.track).frame(height: 4).clipShape(RoundedRectangle(cornerRadius: Theme.Radius.xs))
            }
        }
    }
}
