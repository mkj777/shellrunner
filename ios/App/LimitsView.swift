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

/// The limits of all accounts as the desktop shows them: closed only what is nearly used up.
struct LimitsBand: View {
    var lines: [AccountLine]
    var refresh: (AccountLine) -> Void
    @State private var open = false

    var body: some View {
        VStack(spacing: 0) {
            Button {
                open.toggle()
            } label: {
                HStack(spacing: Theme.Space.s2) {
                    Text("Limits").font(Theme.Text.micro).textCase(.uppercase).tracking(0.9)
                    Spacer()
                    Image(systemName: open ? "chevron.up" : "chevron.down").font(.system(size: 11))
                }
                .foregroundStyle(Theme.muted)
                .padding(.horizontal, Theme.Space.s4)
                .frame(minHeight: Theme.touch)
                .contentShape(Rectangle())
                .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("limits")
            .accessibilityValue(open ? "open" : "closed")
            ForEach(lines.filter { open || !$0.near.isEmpty || $0.tight != nil }) { line in
                AccountLimits(line: line, open: open) { refresh(line) }
                    .padding(.horizontal, Theme.Space.s4)
                    .padding(.bottom, Theme.Space.s3)
            }
            Hairline()
        }
        .background(Theme.chrome)
    }
}

/// One account; a tap asks for new values.
private struct AccountLimits: View {
    var line: AccountLine
    var open: Bool
    var refresh: () -> Void

    private var usage: Usage? { line.usage }

    private var monthlyOnly: Bool {
        usage?.monthly != nil && usage?.fiveHour == nil && usage?.sevenDay == nil
    }

    private var stale: String {
        if usage?.loading == true && usage?.fetchedAt == nil { return "loading…" }
        guard let fetched = usage?.fetchedAt, Date().timeIntervalSince1970 - fetched / 1000 > 600 else { return "" }
        return LimitText.ago(fetched)
    }

    private var title: some View {
        HStack(spacing: Theme.Space.s2) {
            ProviderIcon(provider: line.account.kind)
            Text(line.account.name).font(Theme.Text.sm.weight(.semibold)).foregroundStyle(Theme.ink).lineLimit(1)
        }
    }

    private var state: some View {
        HStack(spacing: Theme.Space.s2) {
            if open && !stale.isEmpty { Text(stale).foregroundStyle(Theme.faint) }
            if !open && !line.near.isEmpty {
                Text(line.near.joined(separator: " · ")).fontWeight(.bold).foregroundStyle(Theme.danger)
            }
            if let tight = line.tight {
                Text(LimitText.forecast(tight)).foregroundStyle(tight.level == "red" ? Theme.danger : Theme.warn)
            }
        }
        .font(Theme.Text.micro)
    }

    var body: some View {
        Button(action: refresh) {
            VStack(alignment: .leading, spacing: 6) {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: Theme.Space.s2) { title; Spacer(); state }
                    VStack(alignment: .leading, spacing: 2) { title; state }
                }
                if open {
                    if !monthlyOnly {
                        limit("5h", usage?.fiveHour)
                        limit("7d", usage?.sevenDay)
                    }
                    if let monthly = usage?.monthly { limit("30d", monthly) }
                }
            }
            .opacity(usage?.loading == true ? 0.7 : 1)
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private func limit(_ label: String, _ window: Window?) -> some View {
        let percent = window?.utilization.map { Int($0.rounded()) }
        let level = LimitLevel(percent: percent ?? 0)
        let name = Text(label).foregroundStyle(Theme.muted).fixedSize().frame(minWidth: 26, alignment: .leading)
        let value = Text(percent.map { "\($0)%" } ?? "–").fontWeight(.bold).fixedSize()
            .foregroundStyle(percent == nil ? Theme.muted : level == .ok ? Theme.ink : level.color)
            .frame(minWidth: 36, alignment: .trailing)
        let resets = Text(percent == nil ? "" : LimitText.resetIn(window?.resetsAt)).foregroundStyle(Theme.faint)
            .fixedSize().frame(minWidth: 52, alignment: .trailing)
        let runway = Runway(filled: LimitText.segments(percent: percent ?? 0), color: level.color)
            .accessibilityHidden(true)
        return ViewThatFits(in: .horizontal) {
            HStack(spacing: Theme.Space.s2) { name; runway.frame(minWidth: 80, idealWidth: 80, maxWidth: .infinity); value; resets }
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: Theme.Space.s2) { name; value }
                resets
                runway
            }
        }
        .font(Theme.Text.micro)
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
