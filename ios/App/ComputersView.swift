import ShellrunnerKit
import SwiftUI

/// Something that waits for "close it although an agent runs there".
private struct Closing: Identifiable {
    var id: String
    var close: (_ force: Bool) async throws -> Void
}

private struct NewWorkspace: Identifiable {
    var id: String
}

struct ComputersView: View {
    @Binding var path: [ChatRoute]
    @Environment(Phone.self) private var phone
    @State private var closing: Closing?
    @State private var creating: NewWorkspace?
    @State private var settings = false
    @State private var problem: String?

    var body: some View {
        List {
            if let hint = phone.unreachableHint {
                Section { Text(hint).foregroundStyle(Theme.warn) }
            }
            ForEach(phone.computers) { computer in
                Section {
                    HStack {
                        Text(computer.name).font(.headline)
                        Spacer()
                        Text(computer.outdated ? "update needed" : computer.online ? "online" : "not reachable")
                            .font(.caption)
                            .foregroundStyle(computer.online ? Theme.brand : Theme.warn)
                    }
                    if computer.outdated { Text(HostError.outdated.localizedDescription) }
                }
                if computer.online, let snapshot = computer.snapshot {
                    workspaces(computer, snapshot)
                    limits(snapshot)
                }
            }
        }
        .graphite()
        .navigationTitle("shellrunner")
        .toolbar {
            Button("Settings", systemImage: "gearshape") { settings = true }
        }
        .sheet(isPresented: $settings) { SettingsView() }
        .sheet(item: $creating) { creating in
            NewWorkspaceView(computer: creating.id) { tab in
                path = [ChatRoute(computer: creating.id, tab: tab)]
            }
        }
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

    @ViewBuilder
    private func workspaces(_ computer: Computer, _ snapshot: Snapshot) -> some View {
        ForEach(snapshot.workspaces) { workspace in
            Section {
                ForEach(workspace.tabIds, id: \.self) { id in
                    if let tab = snapshot.tabs[id], tab.kind == "term" {
                        row(computer.id, id, tab, workspace: workspace.name)
                    } else if let tab = snapshot.tabs[id] {
                        Label(tab.label, systemImage: "globe").foregroundStyle(Theme.muted)
                    }
                }
            } header: {
                HStack {
                    Text(workspace.name)
                    Spacer()
                    Menu {
                        Button("New terminal", systemImage: "plus") {
                            run {
                                let tab = try await phone.newTab(on: computer.id, workspace: workspace.id)
                                path = [ChatRoute(computer: computer.id, tab: tab)]
                            }
                        }
                        Button("Close workspace", systemImage: "xmark", role: .destructive) {
                            close(workspace.id) { force in
                                try await phone.closeWorkspace(computer.id, workspace.id, force: force)
                            }
                        }
                    } label: {
                        Image(systemName: "ellipsis.circle")
                    }
                    .accessibilityLabel("Workspace \(workspace.name)")
                }
            }
        }
        Section {
            Button("New workspace", systemImage: "folder.badge.plus") { creating = NewWorkspace(id: computer.id) }
        }
    }

    private func row(_ computer: String, _ id: String, _ tab: ShellrunnerKit.Tab, workspace: String) -> some View {
        NavigationLink(value: ChatRoute(computer: computer, tab: id)) {
            HStack {
                if let agent = tab.agent { ProviderIcon(provider: agent) }
                Text(tab.label).font(Theme.mono)
                Spacer()
                if tab.waiting {
                    Label("waiting", systemImage: "bell.fill").font(.caption).foregroundStyle(Theme.warn)
                } else if let agent = tab.agent {
                    Text(tab.status ?? agent).font(.caption).foregroundStyle(Theme.muted)
                }
            }
        }
        .accessibilityIdentifier("tab-\(workspace)")
        .swipeActions {
            Button("Close", role: .destructive) {
                close(id) { force in try await phone.closeTab(computer, id, force: force) }
            }
        }
    }

    @ViewBuilder
    private func limits(_ snapshot: Snapshot) -> some View {
        let known = snapshot.accounts.filter { !$0.hidden }
        if !known.isEmpty {
            Section("Limits") {
                ForEach(known) { account in
                    HStack {
                        ProviderIcon(provider: account.kind)
                        Text(account.name)
                        Spacer()
                        let used = snapshot.usage[account.id].map(percent) ?? ""
                        Text(used.isEmpty ? "–" : used).font(Theme.mono)
                            .foregroundStyle(used.isEmpty ? Theme.muted : Theme.ink)
                    }
                }
            }
        }
    }

    private func percent(_ usage: Usage) -> String {
        [("5h", usage.fiveHour), ("7d", usage.sevenDay), ("30d", usage.monthly)]
            .compactMap { name, window in window?.utilization.map { "\(name) \(Int($0))%" } }
            .joined(separator: "  ")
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
