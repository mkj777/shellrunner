import ShellrunnerKit
import SwiftUI

/// Something that waits for "close it although an agent runs there".
private struct Closing: Identifiable {
    var id: String
    var close: (_ force: Bool) async throws -> Void
}

struct ComputersView: View {
    @Binding var path: [ChatRoute]
    @Binding var chosen: String?
    @Environment(Phone.self) private var phone
    @State private var closing: Closing?
    @State private var problem: String?

    var body: some View {
        List {
            if let hint = phone.unreachableHint {
                Section { Text(hint).foregroundStyle(Theme.warn) }
            }
            Section {
                ForEach(phone.computers) { computerRow($0) }
            }
            ForEach(shown.filter(\.online)) { computer in
                if let snapshot = computer.snapshot {
                    if shown.count > 1 {
                        Section {} header: { Text(computer.name) }
                    }
                    workspaces(computer, snapshot)
                    limits(computer.id, snapshot)
                }
            }
        }
        .graphite()
        .listSectionSpacing(.compact)
        .navigationTitle("shellrunner")
        .alert("An agent is still running there", isPresented: .constant(closing != nil), presenting: closing) { item in
            Button("Close", role: .destructive) {
                closing = nil
                run { try await item.close(true) }
            }
            Button("Cancel", role: .cancel) { closing = nil }
        }
        .alert("That did not work", isPresented: .constant(problem != nil)) {
            Button("OK") { problem = nil }
        } message: {
            Text(problem ?? "")
        }
    }

    /// The chosen computer, or all of them.
    private var shown: [Computer] {
        let one = phone.computers.filter { $0.id == chosen }
        return one.isEmpty ? phone.computers : one
    }

    private func computerRow(_ computer: Computer) -> some View {
        Button {
            chosen = chosen == computer.id ? nil : computer.id
        } label: {
            VStack(alignment: .leading, spacing: 4) {
                HStack {
                    Text(computer.name).font(.headline).foregroundStyle(Theme.ink)
                    if chosen == computer.id { Image(systemName: "checkmark") }
                    Spacer()
                    Text(computer.outdated ? "update needed" : computer.online ? "online" : "not reachable")
                        .font(.caption)
                        .foregroundStyle(computer.online ? Theme.brand : Theme.warn)
                }
                if computer.outdated { Text(HostError.outdated.localizedDescription).foregroundStyle(Theme.ink) }
            }
        }
        .disabled(!computer.online)
        .accessibilityIdentifier("computer")
        .accessibilityAddTraits(chosen == computer.id ? .isSelected : [])
    }

    /// One card per workspace; its first row names it and holds its menu.
    @ViewBuilder
    private func workspaces(_ computer: Computer, _ snapshot: Snapshot) -> some View {
        ForEach(snapshot.workspaces) { workspace in
            Section {
                ForEach(Array(workspace.tabIds.enumerated()), id: \.element) { index, id in
                    if let tab = snapshot.tabs[id] {
                        row(computer.id, id, tab, workspace: workspace, first: index == 0)
                    }
                }
            }
        }
    }

    private func row(
        _ computer: String, _ id: String, _ tab: ShellrunnerKit.Tab, workspace: Workspace, first: Bool
    ) -> some View {
        HStack(spacing: 10) {
            Button {
                path.append(ChatRoute(computer: computer, tab: id))
            } label: {
                HStack(spacing: 10) {
                    if tab.kind != "term" {
                        Image(systemName: "globe").foregroundStyle(Theme.muted)
                    } else if let agent = tab.agent {
                        ProviderIcon(provider: agent)
                    } else {
                        Image(systemName: "terminal").font(.footnote).foregroundStyle(Theme.muted)
                    }
                    VStack(alignment: .leading, spacing: 2) {
                        if first { Text(workspace.name).fontWeight(.semibold) }
                        Text(tab.label).font(Theme.mono).foregroundStyle(first ? Theme.muted : Theme.ink)
                            .lineLimit(1)
                    }
                    Spacer()
                    if tab.waiting {
                        Label("waiting", systemImage: "bell.fill").font(.caption).foregroundStyle(Theme.warn)
                    } else if tab.agent != nil, let status = tab.status {
                        Text(status).font(.caption).foregroundStyle(Theme.muted)
                    }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(tab.kind != "term")
            .accessibilityIdentifier("tab-\(workspace.name)")
            if first { menu(computer, workspace) }
        }
        .swipeActions {
            Button("Close", role: .destructive) {
                close(id) { force in try await phone.closeTab(computer, id, force: force) }
            }
        }
    }

    private func menu(_ computer: String, _ workspace: Workspace) -> some View {
        Menu {
            Button("New terminal", systemImage: "plus") {
                run {
                    let tab = try await phone.newTab(on: computer, workspace: workspace.id)
                    path.append(ChatRoute(computer: computer, tab: tab))
                }
            }
            Button("Close workspace", systemImage: "xmark", role: .destructive) {
                close(workspace.id) { force in
                    try await phone.closeWorkspace(computer, workspace.id, force: force)
                }
            }
        } label: {
            Image(systemName: "ellipsis")
                .foregroundStyle(Theme.muted)
                .frame(width: 36, height: 36)
                .contentShape(Rectangle())
        }
        .buttonStyle(.borderless)
        .accessibilityLabel("Workspace \(workspace.name)")
    }

    @ViewBuilder
    private func limits(_ computer: String, _ snapshot: Snapshot) -> some View {
        let accounts = snapshot.accounts.filter { !$0.hidden }
        if !accounts.isEmpty {
            Section("Limits") {
                if let forecast = snapshot.forecast {
                    Text(sentence(forecast))
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(
                            forecast.level == "red" ? Theme.danger : forecast.level == "amber" ? Theme.warn : Theme.ink)
                }
                ForEach(accounts) { account in
                    AccountLimits(account: account, usage: snapshot.usage[account.id]) {
                        run { try await phone.refreshLimits(computer, account.id) }
                    }
                }
            }
        }
    }

    private func sentence(_ forecast: Forecast) -> String {
        guard let at = forecast.at else { return forecast.text }
        let moment = Date(timeIntervalSince1970: at)
        let format = Calendar.current.isDateInToday(moment)
            ? Date.FormatStyle.dateTime.hour().minute() : .dateTime.weekday(.abbreviated).hour().minute()
        return "\(forecast.text) \(moment.formatted(format))"
    }

    private func run(_ action: @escaping () async throws -> Void) {
        Task {
            do { try await action() } catch { problem = error.localizedDescription }
        }
    }

    private func close(_ id: String, _ action: @escaping (Bool) async throws -> Void) {
        Task {
            do {
                try await action(false)
            } catch HostError.agentRunning {
                closing = Closing(id: id, close: action)
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}
