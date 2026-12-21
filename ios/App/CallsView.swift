import ShellrunnerKit
import SwiftUI

/// The bar under the header while calls wait; a tap opens them.
struct CallsBanner: View {
    var count: Int
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: Theme.Space.s3) {
                StatusDot(tone: .warn)
                Text(count == 1 ? "1 call waits for you" : "\(count) calls wait for you")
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
        .accessibilityIdentifier("calls-banner")
    }
}

/// The tool calls Claude Code holds on the computers, each with the user's yes or no.
struct CallsView: View {
    @Environment(Phone.self) private var phone
    @Environment(\.dismiss) private var dismiss
    @State private var deciding: Set<String> = []
    @State private var problem: String?

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text("Waiting for you").font(Theme.Text.title).foregroundStyle(Theme.ink)
                Spacer()
                Button("Done") { dismiss() }
                    .buttonStyle(.shell(.quiet))
                    .accessibilityIdentifier("calls-done")
            }
            .padding(.horizontal, Theme.Space.s4)
            .frame(minHeight: Theme.touch)
            Hairline()
            ScrollView {
                LazyVStack(alignment: .leading, spacing: Theme.Space.s4) {
                    if phone.heldCalls.isEmpty {
                        Text("Nothing waits for you.")
                            .font(Theme.Text.base).foregroundStyle(Theme.muted)
                            .accessibilityIdentifier("calls-empty")
                    }
                    ForEach(phone.heldCalls, id: \.call.id) { entry in
                        card(entry.computer, entry.call)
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

    private func card(_ computer: Computer, _ held: HeldCall) -> some View {
        VStack(alignment: .leading, spacing: Theme.Space.s3) {
            Text([computer.name, held.workspace].filter { !$0.isEmpty }.joined(separator: " · "))
                .font(Theme.Text.micro).textCase(.uppercase).tracking(0.9).foregroundStyle(Theme.muted)
            Text("\(held.isPrompt ? "Permission prompt" : "Blocked by auto mode"): \(held.tool)")
                .font(Theme.Text.lg.weight(.semibold)).foregroundStyle(Theme.ink)
                .fixedSize(horizontal: false, vertical: true)
            if !held.reason.isEmpty {
                Text("Reason: \(held.reason)")
                    .font(Theme.Text.base).foregroundStyle(Theme.inkSecondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if !held.about.isEmpty {
                Text("The agent says: \(held.about)")
                    .font(Theme.Text.sm).foregroundStyle(Theme.muted)
                    .fixedSize(horizontal: false, vertical: true)
            }
            VStack(alignment: .leading, spacing: Theme.Space.s2) {
                Text(held.cwd).font(Theme.Text.mono).foregroundStyle(Theme.muted)
                    .fixedSize(horizontal: false, vertical: true)
                Text(held.call)
                    .font(Theme.Text.mono).foregroundStyle(Theme.ink)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(Theme.Space.s3)
                    .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.sm))
                    .overlay(RoundedRectangle(cornerRadius: Theme.Radius.sm).stroke(Theme.line))
            }
            if held.cut {
                Text("Too long to be shown in full, so it can only be allowed in the terminal.")
                    .font(Theme.Text.sm).foregroundStyle(Theme.muted)
                    .fixedSize(horizontal: false, vertical: true)
            }
            VStack(spacing: Theme.Space.s2) {
                Button { decide(computer, held, yes: true) } label: {
                    Text("Approve once").frame(maxWidth: .infinity)
                }
                .buttonStyle(.shell(.primary))
                .disabled(held.cut)
                .accessibilityIdentifier("approve")
                Button { decide(computer, held, yes: false) } label: {
                    Text("Deny").frame(maxWidth: .infinity)
                }
                .buttonStyle(.shell(.danger))
                .accessibilityIdentifier("deny")
            }
            .disabled(deciding.contains(held.id))
        }
        .padding(Theme.Space.s4)
        .background(Theme.chrome, in: RoundedRectangle(cornerRadius: Theme.Radius.md))
        .overlay(RoundedRectangle(cornerRadius: Theme.Radius.md).stroke(Theme.lineStrong))
        .accessibilityElement(children: .contain)
    }

    private func decide(_ computer: Computer, _ held: HeldCall, yes: Bool) {
        deciding.insert(held.id)
        Task {
            do {
                try await phone.decide(computer.id, held.id, yes: yes)
            } catch {
                problem = error.localizedDescription
            }
            deciding.remove(held.id)
        }
    }
}
