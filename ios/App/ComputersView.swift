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
                Notice(text: hint).rowStyle()
            }
            computers.rowStyle()
            ForEach(shown.filter(\.online)) { computer in
                if let snapshot = computer.snapshot {
                    if shown.count > 1 { SectionLabel(computer.name).rowStyle() }
                    workspaces(computer, snapshot)
                    limits(computer.id, snapshot)
                }
            }
            Color.clear.frame(height: Theme.Space.s5).rowStyle()
        }
        .listStyle(.plain)
        .environment(\.defaultMinListRowHeight, 1)
        .graphite()
        .alert("An agent is still working there", isPresented: .constant(closing != nil), presenting: closing) { item in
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

    /// The computers as chips; a tap on an online one shows only it.
    private var computers: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: Theme.Space.s2) {
                ForEach(phone.computers) { chip($0) }
            }
            .padding(.horizontal, Theme.Space.s4)
            .padding(.vertical, Theme.Space.s3)
        }
    }

    /// A long host name would push the other computers off the screen.
    private func short(_ name: String) -> String {
        name.count > 20 ? name.prefix(19) + "…" : name
    }

    private func chip(_ computer: Computer) -> some View {
        let picked = chosen == computer.id
        return Button {
            chosen = picked ? nil : computer.id
        } label: {
            HStack(spacing: Theme.Space.s2) {
                StatusDot(tone: computer.outdated ? .warn : computer.online ? .ok : .off)
                VStack(alignment: .leading, spacing: 1) {
                    Text(short(computer.name)).font(Theme.Text.monoBase).foregroundStyle(computer.online ? Theme.ink : Theme.muted)
                        .lineLimit(1).accessibilityLabel(computer.name)
                    Text(computer.outdated ? "update needed" : computer.online ? "online" : "not reachable")
                        .font(Theme.Text.micro).foregroundStyle(computer.outdated ? Theme.warn : Theme.muted)
                }
            }
            .padding(.horizontal, Theme.Space.s3)
            .frame(minHeight: Theme.touch)
            .background(picked ? Theme.selected : Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.sm))
            .overlay(RoundedRectangle(cornerRadius: Theme.Radius.sm).stroke(picked ? Theme.brand : Theme.lineStrong))
        }
        .buttonStyle(.plain)
        .disabled(!computer.online)
        .accessibilityIdentifier("computer-\(computer.name)")
        .accessibilityAddTraits(picked ? .isSelected : [])
    }

    /// The chosen computer, or all of them.
    private var shown: [Computer] {
        let one = phone.computers.filter { $0.id == chosen }
        return one.isEmpty ? phone.computers : one
    }

    /// One block per workspace: its name and menu, then a row for each terminal.
    @ViewBuilder
    private func workspaces(_ computer: Computer, _ snapshot: Snapshot) -> some View {
        ForEach(snapshot.workspaces) { workspace in
            VStack(spacing: 0) {
                Hairline()
                HStack {
                    Text(workspace.name).font(Theme.Text.lg.weight(.semibold)).foregroundStyle(Theme.ink).lineLimit(1)
                    Spacer(minLength: 0)
                    menu(computer.id, workspace).fixedSize()
                }
                .padding(.leading, Theme.Space.s4)
                .frame(minHeight: Theme.touch)
            }
            .rowStyle()
            ForEach(workspace.tabIds, id: \.self) { id in
                if let tab = snapshot.tabs[id] {
                    row(computer.id, id, tab, workspace: workspace)
                        .rowStyle()
                        .swipeActions {
                            Button("Close", role: .destructive) {
                                close(id) { force in try await phone.closeTab(computer.id, id, force: force) }
                            }
                        }
                }
            }
        }
    }

    private func row(_ computer: String, _ id: String, _ tab: ShellrunnerKit.Tab, workspace: Workspace) -> some View {
        Button {
            path.append(ChatRoute(computer: computer, tab: id))
        } label: {
            HStack(spacing: Theme.Space.s3) {
                Group {
                    if tab.kind != "term" {
                        Image(systemName: "globe").font(.system(size: 14)).foregroundStyle(Theme.muted)
                    } else if let agent = tab.agent {
                        ProviderIcon(provider: agent)
                    } else {
                        Image(systemName: "terminal").font(.system(size: 14)).foregroundStyle(Theme.muted)
                    }
                }
                .frame(width: 20)
                Text(tab.label).font(Theme.Text.monoBase).foregroundStyle(Theme.ink).lineLimit(1)
                Spacer()
                if tab.waiting {
                    StatusDot(tone: .unread)
                    Text("waiting").font(Theme.Text.xs).foregroundStyle(Theme.brand)
                } else if tab.agent != nil, let status = tab.status {
                    StatusDot(tone: status.lowercased().contains("work") ? .busy : .off)
                    Text(status).font(Theme.Text.xs).foregroundStyle(Theme.muted)
                }
            }
            .padding(.horizontal, Theme.Space.s4)
            .frame(minHeight: Theme.touch + 4)
            .cursorBar(tab.waiting)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(tab.kind != "term")
        .accessibilityIdentifier("tab-\(workspace.name)")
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
                .font(.system(size: 17))
                .foregroundStyle(Theme.muted)
                .frame(width: Theme.touch, height: Theme.touch)
                .contentShape(Rectangle())
        }
        .buttonStyle(.borderless)
        .accessibilityLabel("Workspace \(workspace.name)")
    }

    @ViewBuilder
    private func limits(_ computer: String, _ snapshot: Snapshot) -> some View {
        let accounts = snapshot.accounts.filter { !$0.hidden }
        if !accounts.isEmpty {
            VStack(spacing: 0) {
                Hairline()
                SectionLabel("Limits")
            }
            .rowStyle()
            if let forecast = snapshot.forecast {
                Text(sentence(forecast))
                    .font(Theme.Text.sm.weight(.semibold))
                    .foregroundStyle(
                        forecast.level == "red" ? Theme.danger : forecast.level == "amber" ? Theme.warn : Theme.ink)
                    .padding(.horizontal, Theme.Space.s4).padding(.bottom, Theme.Space.s3)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .rowStyle()
            }
            ForEach(accounts) { account in
                VStack(spacing: 0) {
                    AccountLimits(account: account, usage: snapshot.usage[account.id]) {
                        run { try await phone.refreshLimits(computer, account.id) }
                    }
                    .padding(Theme.Space.s4)
                    Hairline()
                }
                .rowStyle()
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
