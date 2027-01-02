import ShellrunnerKit
import SwiftUI

extension LimitLevel {
    var color: Color {
        switch self {
        case .ok: Theme.brand
        case .warn: Theme.warn
        case .danger: Theme.danger
        }
    }
}

struct LimitsView: View {
    @Environment(Phone.self) private var phone
    @State private var problem: String?
    @State private var refreshing = false

    private var online: [Computer] { phone.computers.filter(\.online) }

    var body: some View {
        let lines = AccountLine.merged(online.compactMap { host in host.snapshot.map { (host.id, $0) } })
        ScrollView {
            VStack(spacing: 14) {
                HStack {
                    Text("Usage across computers").foregroundStyle(Theme.muted)
                    Spacer()
                    Button {
                        refreshing = true
                        problem = nil
                        Task {
                            for host in online {
                                do { try await phone.refresh(host.id) }
                                catch { problem = error.localizedDescription }
                            }
                            refreshing = false
                        }
                    } label: {
                        Image(systemName: "arrow.clockwise").frame(width: 44, height: 44)
                    }
                    .accessibilityLabel("Refresh limits")
                    .disabled(online.isEmpty || refreshing)
                }
                if let problem { Notice(text: problem) }
                if lines.isEmpty { Text(phone.unreachableHint ?? "No visible accounts").foregroundStyle(Theme.muted) }
                ForEach(lines) { line in
                    AccountLimits(line: line)
                        .padding(16).background(Theme.field, in: .rect(cornerRadius: 12))
                        .overlay { RoundedRectangle(cornerRadius: 12).stroke(Theme.lineStrong) }
                }
            }.padding(.horizontal)
        }
    }
}

/// One account and the readings it has received.
private struct AccountLimits: View {
    var line: AccountLine

    private var usage: Usage? { line.usage }

    private var monthlyOnly: Bool {
        usage?.monthly != nil && usage?.fiveHour == nil && usage?.sevenDay == nil
    }

    private var stale: String {
        if usage?.loading == true && usage?.fetchedAt == nil { return "loading…" }
        guard let fetched = usage?.fetchedAt else { return "No data" }
        return LimitText.ago(fetched)
    }

    private var title: some View {
        HStack(spacing: Theme.Space.s2) {
            ProviderIcon(provider: line.account.kind)
            Text(line.account.name).font(Theme.Text.lg.weight(.semibold)).foregroundStyle(Theme.ink).lineLimit(1)
        }
    }

    private var state: some View {
        HStack(spacing: Theme.Space.s2) {
            Text(stale).foregroundStyle(Theme.faint)
            if let tight = line.tight {
                Text(LimitText.forecast(tight)).foregroundStyle(tight.level == "red" ? Theme.danger : Theme.warn)
            }
        }
        .font(Theme.Text.micro)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: Theme.Space.s2) { title; Spacer(); state }
                VStack(alignment: .leading, spacing: 2) { title; state }
            }
            if let plan = usage?.plan ?? line.account.subscription {
                Text(plan).font(.footnote).foregroundStyle(Theme.muted)
            }
            Group {
                if !monthlyOnly {
                    limit("5h", usage?.fiveHour)
                    limit("7d", usage?.sevenDay)
                }
                if let monthly = usage?.monthly { limit("30d", monthly) }
            }
        }
        .opacity(usage?.loading == true ? 0.7 : 1)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func limit(_ label: String, _ window: Window?) -> some View {
        let percent = window?.utilization.map { Int($0.rounded()) }
        let level = LimitLevel(percent: percent ?? 0)
        let name = Text(label).foregroundStyle(Theme.muted).fixedSize().frame(minWidth: 26, alignment: .leading)
        let value = Text(percent.map { "\($0)%" } ?? "–").fontWeight(.bold).fixedSize()
            .foregroundStyle(percent == nil ? Theme.muted : level == .ok ? Theme.ink : level.color)
            .frame(minWidth: 36, alignment: .trailing)
        let reset = LimitText.resetIn(window?.resetsAt)
        let resets = Text(percent == nil ? "" : reset.isEmpty ? "unused" : reset == "soon" ? "expired" : reset).foregroundStyle(Theme.faint)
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

/// How much of a limit is used, in ten steps.
private struct Runway: View {
    var filled: Int
    var color: Color

    var body: some View {
        HStack(spacing: 2) {
            ForEach(0..<LimitText.segmentCount, id: \.self) { step in
                Rectangle().fill(step < filled ? color : Theme.track).frame(height: 10).clipShape(RoundedRectangle(cornerRadius: Theme.Radius.xs))
            }
        }
    }
}
