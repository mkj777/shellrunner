import ShellrunnerKit
import SwiftUI

/// The bar under the header while approvals wait; a tap opens them.
struct ApprovalsBanner: View {
    var count: Int
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: Theme.Space.s3) {
                StatusDot(tone: .warn)
                Text(count == 1 ? "1 approval waits for you" : "\(count) approvals wait for you")
                    .font(Theme.Text.base.weight(.semibold))
                    .foregroundStyle(Theme.ink)
                    .multilineTextAlignment(.leading)
                Spacer(minLength: Theme.Space.s2)
                Image(systemName: "chevron.right").font(Theme.Text.sm).foregroundStyle(Theme.muted)
            }
            .padding(.horizontal, Theme.Space.s4)
            .padding(.vertical, Theme.Space.s3)
            .frame(minHeight: Theme.touch)
            .background(Theme.warn.opacity(0.14))
            .overlay(alignment: .leading) { Rectangle().fill(Theme.warn).frame(width: 2) }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("approvals-banner")
    }
}

/// What the chef mode asks the user: every open approval with its exact commands.
struct ApprovalsView: View {
    @Environment(Phone.self) private var phone
    @Environment(\.dismiss) private var dismiss
    @State private var deciding: Set<String> = []
    @State private var problem: String?

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text("Approvals").font(Theme.Text.title).foregroundStyle(Theme.ink)
                Spacer()
                Button("Done") { dismiss() }
                    .buttonStyle(.shell(.quiet))
                    .accessibilityIdentifier("approvals-done")
            }
            .padding(.horizontal, Theme.Space.s4)
            .frame(minHeight: Theme.touch)
            Hairline()
            ScrollView {
                LazyVStack(alignment: .leading, spacing: Theme.Space.s4) {
                    if phone.openApprovals.isEmpty {
                        Text("Nothing waits for you.")
                            .font(Theme.Text.base).foregroundStyle(Theme.muted)
                            .accessibilityIdentifier("approvals-empty")
                    }
                    ForEach(phone.openApprovals, id: \.approval.id) { entry in
                        card(entry.computer, entry.approval)
                    }
                }
                .padding(Theme.Space.s4)
            }
        }
        .background(Theme.canvas)
        .alert("That did not work", isPresented: .constant(problem != nil)) {
            Button("OK") { problem = nil }
        } message: {
            Text(problem ?? "")
        }
    }

    private func card(_ computer: Computer, _ approval: Approval) -> some View {
        VStack(alignment: .leading, spacing: Theme.Space.s3) {
            Text(origin(computer, approval))
                .font(Theme.Text.micro).textCase(.uppercase).tracking(0.9).foregroundStyle(Theme.muted)
            Text(approval.action)
                .font(Theme.Text.lg.weight(.semibold)).foregroundStyle(Theme.ink)
                .fixedSize(horizontal: false, vertical: true)
            if !approval.reason.isEmpty {
                Text(approval.reason)
                    .font(Theme.Text.base).foregroundStyle(Theme.inkSecondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if let ci = approval.ci {
                Text("CI: \(ci)").font(Theme.Text.sm).foregroundStyle(Theme.muted)
                    .fixedSize(horizontal: false, vertical: true)
            }
            VStack(alignment: .leading, spacing: Theme.Space.s2) {
                Text("Runs exactly")
                    .font(Theme.Text.micro).textCase(.uppercase).tracking(0.9).foregroundStyle(Theme.muted)
                ForEach(Array(approval.commands.enumerated()), id: \.offset) { _, command in
                    Text(command)
                        .font(Theme.Text.mono).foregroundStyle(Theme.ink)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(Theme.Space.s3)
                        .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.sm))
                        .overlay(RoundedRectangle(cornerRadius: Theme.Radius.sm).stroke(Theme.line))
                }
            }
            VStack(spacing: Theme.Space.s2) {
                Button { decide(computer, approval, approve: true) } label: {
                    Text("Approve").frame(maxWidth: .infinity)
                }
                .buttonStyle(.shell(.primary))
                .accessibilityIdentifier("approve-\(approval.id)")
                Button { decide(computer, approval, approve: false) } label: {
                    Text("Deny").frame(maxWidth: .infinity)
                }
                .buttonStyle(.shell(.danger))
                .accessibilityIdentifier("deny-\(approval.id)")
            }
            .disabled(deciding.contains(approval.id))
        }
        .padding(Theme.Space.s4)
        .background(Theme.chrome, in: RoundedRectangle(cornerRadius: Theme.Radius.md))
        .overlay(RoundedRectangle(cornerRadius: Theme.Radius.md).stroke(Theme.lineStrong))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("approval-\(approval.id)")
    }

    private func origin(_ computer: Computer, _ approval: Approval) -> String {
        let place = [approval.workspace, approval.project].filter { !$0.isEmpty }
        let names = Set(place).count < place.count ? [place[0]] : place
        let multiple = phone.computers.count > 1
        return ((multiple ? [computer.name] : []) + [approval.agent] + names).filter { !$0.isEmpty }.joined(separator: " · ")
    }

    private func decide(_ computer: Computer, _ approval: Approval, approve: Bool) {
        deciding.insert(approval.id)
        Task {
            do {
                try await phone.decide(computer.id, ids: [approval.id], approve: approve)
            } catch {
                problem = error.localizedDescription
            }
            deciding.remove(approval.id)
        }
    }
}
