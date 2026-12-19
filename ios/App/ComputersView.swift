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
    @AppStorage("folded") private var folded = ""

    var body: some View {
        List {
            if !accounts.isEmpty {
                LimitsBand(lines: accounts) { line in
                    run { try await phone.refreshLimits(line.computer, line.account.id) }
                }
                .rowStyle()
            }
            if let hint = phone.unreachableHint {
                Notice(text: hint).rowStyle()
            }
            computers.rowStyle()
            ForEach(shown.filter(\.online)) { computer in
                if let snapshot = computer.snapshot {
                    if phone.computers.count > 1 { line(computer, snapshot).rowStyle() }
                    if !isFolded(computer.id) { workspaces(computer, snapshot) }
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

    /// The computers as chips sharing the width; a tap on an online one shows only it.
    private var computers: some View {
        HStack(spacing: Theme.Space.s2) {
            ForEach(phone.computers) { chip($0) }
        }
        .padding(.horizontal, Theme.Space.s4)
        .padding(.vertical, Theme.Space.s3)
        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
    }

    private func chip(_ computer: Computer) -> some View {
        let picked = chosen == computer.id
        return Button {
            chosen = picked ? nil : computer.id
        } label: {
            HStack(spacing: Theme.Space.s2) {
                StatusDot(tone: computer.outdated ? .warn : computer.online ? .ok : .off)
                VStack(alignment: .leading, spacing: 1) {
                    Text(computer.name).font(Theme.Text.monoBase).foregroundStyle(computer.online ? Theme.ink : Theme.muted)
                        .lineLimit(1)
                    Text(computer.outdated ? "update needed" : computer.online ? "online" : "not reachable")
                        .font(Theme.Text.micro).foregroundStyle(computer.outdated ? Theme.warn : Theme.muted)
                }
            }
            .padding(.horizontal, Theme.Space.s3)
            .frame(maxWidth: .infinity, minHeight: Theme.touch, alignment: .leading)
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

    private var accounts: [AccountLine] {
        AccountLine.merged(phone.computers.compactMap { computer in
            computer.online ? computer.snapshot.map { (computer.id, $0) } : nil
        })
    }

    private func isFolded(_ id: String) -> Bool {
        folded.split(separator: ",").contains(Substring(id))
    }

    private func fold(_ id: String) {
        var ids = folded.split(separator: ",").map(String.init)
        if ids.contains(id) { ids.removeAll { $0 == id } } else { ids.append(id) }
        folded = ids.joined(separator: ",")
    }

    /// A computer's line folds its workspaces away and keeps saying what needs the user.
    private func line(_ computer: Computer, _ snapshot: Snapshot) -> some View {
        let shut = isFolded(computer.id)
        let waiting = snapshot.workspaces.reduce(0) { $0 + $1.waiting }
        return VStack(spacing: 0) {
            Hairline()
            Button {
                fold(computer.id)
            } label: {
                HStack(spacing: Theme.Space.s2) {
                    Image(systemName: shut ? "chevron.right" : "chevron.down")
                        .font(.system(size: 11)).foregroundStyle(Theme.muted).frame(width: 14)
                    StatusDot(tone: .ok)
                    Text(computer.name).font(Theme.Text.micro).textCase(.uppercase).tracking(0.9)
                        .foregroundStyle(Theme.muted).lineLimit(1)
                    Spacer()
                    if shut && snapshot.workspaces.contains(where: \.busy) { StatusDot(tone: .busy) }
                    if shut && waiting > 0 { badge(waiting) }
                }
                .padding(.horizontal, Theme.Space.s4)
                .frame(minHeight: Theme.touch)
                .contentShape(Rectangle())
                .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Workspaces of \(computer.name)")
            .accessibilityIdentifier("fold-\(computer.name)")
            .accessibilityValue(shut ? "folded" : "open")
        }
    }

    private func badge(_ count: Int) -> some View {
        Text("\(count)").font(Theme.Text.micro.weight(.bold)).foregroundStyle(Theme.canvas)
            .padding(.horizontal, 6).padding(.vertical, 2)
            .background(Theme.brand, in: Capsule())
    }

    /// One block per workspace: a raised head with what it is, its terminals hanging under it.
    @ViewBuilder
    private func workspaces(_ computer: Computer, _ snapshot: Snapshot) -> some View {
        ForEach(snapshot.workspaces) { workspace in
            head(computer.id, workspace).rowStyle()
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

    private func head(_ computer: String, _ workspace: Workspace) -> some View {
        let count = workspace.tabIds.count
        let repos = workspace.repos?.isEmpty == false ? workspace.repos!.joined(separator: ", ") : "No repository"
        return HStack(spacing: Theme.Space.s2) {
            VStack(alignment: .leading, spacing: 1) {
                Text(workspace.name).font(Theme.Text.base.weight(.semibold)).foregroundStyle(Theme.ink).lineLimit(1)
                Text("\(count) \(count == 1 ? "terminal" : "terminals") · \(repos)")
                    .font(Theme.Text.micro).foregroundStyle(Theme.muted).lineLimit(2)
            }
            Spacer(minLength: 0)
            if workspace.chef == true {
                Text("CHEF").font(Theme.Text.micro).foregroundStyle(Theme.brand)
                    .accessibilityLabel("Chef session")
            }
            if let used = workspace.used {
                Text(LimitText.age(used)).font(Theme.Text.micro).foregroundStyle(Theme.faint)
            }
            if workspace.waiting > 0 { badge(workspace.waiting) }
            menu(computer, workspace).fixedSize()
        }
        .padding(.leading, Theme.Space.s4)
        .frame(minHeight: Theme.touch + 4)
        .background(Theme.field)
        .padding(.top, Theme.Space.s2)
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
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
                Text(tab.label).font(Theme.Text.mono).foregroundStyle(Theme.ink).lineLimit(1)
                Spacer()
                if tab.waiting {
                    StatusDot(tone: .unread)
                    Text("waiting").font(Theme.Text.xs).foregroundStyle(Theme.brand)
                } else if tab.agent != nil, let status = tab.status {
                    StatusDot(tone: status.lowercased().contains("work") ? .busy : .off)
                    Text(status).font(Theme.Text.xs).foregroundStyle(Theme.muted)
                }
            }
            .padding(.leading, Theme.Space.s5)
            .padding(.trailing, Theme.Space.s4)
            .frame(minHeight: Theme.touch)
            .overlay(alignment: .leading) {
                Rectangle().fill(Theme.lineStrong).frame(width: 1).padding(.leading, Theme.Space.s4)
            }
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
