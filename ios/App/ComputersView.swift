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
    @Environment(\.dynamicTypeSize) private var size
    @State private var closing: Closing?
    @State private var problem: String?
    let work: Bool
    let create: () -> Void
    @State private var pulls = false

    private var shown: [Computer] {
        phone.computers.filter { chosen == nil || $0.id == chosen }
    }

    private var mainSessions: [Project] {
        shown.filter(\.online).flatMap { host in
            (host.snapshot?.workspaces ?? []).compactMap { workspace -> Project? in
                guard workspace.tabIds.count == 1, let id = workspace.tabIds.first,
                    host.snapshot?.companion(for: id)?.main == true else { return nil }
                return Project(host: host, workspace: workspace)
            }
        }
    }

    private struct Project: Identifiable {
        let host: Computer
        let workspace: Workspace
        var id: String { host.id + "/" + workspace.id }
    }

    private var projects: [Project] {
        let entries = shown.filter(\.online).flatMap { host in
            (host.snapshot?.workspaces ?? []).map { Project(host: host, workspace: $0) }
        }
        let roots = entries.filter { $0.workspace.parent == nil }.sorted {
            let a = $0.workspace, b = $1.workspace
            if (a.pinned == true) != (b.pinned == true) { return a.pinned == true }
            return (a.used ?? 0) > (b.used ?? 0)
        }
        var result = [Project]()
        let byParent = Dictionary(grouping: entries) { $0.host.id + "/" + ($0.workspace.parent ?? "") }
        var seen = Set<String>()
        func add(_ project: Project) {
            guard seen.insert(project.id).inserted else { return }
            result.append(project)
            for child in byParent[project.id] ?? [] { add(child) }
        }
        for item in roots + entries { add(item) }
        return result.filter { entry in
            let w = entry.workspace
            if work {
                return pulls ? w.pullRequest != nil :
                    w.task == true || w.opened == true || w.startedBy != nil || w.busy || w.waiting > 0
            }
            return w.tabIds.count != 1 || entry.host.snapshot?.companion(for: w.tabIds[0])?.main != true
        }
    }

    var body: some View {
        let rows = projects
        List {
            computers.rowStyle()
            if let hint = phone.unreachableHint { Notice(text: hint).rowStyle() }
            if work {
                HStack(spacing: 0) {
                    filter("Tasks", false)
                    filter("Pull requests", true)
                }.rowStyle()
            }
            if rows.isEmpty && shown.contains(where: \.online) {
                Text(work ? (pulls ? "No pull requests" : "No active tasks") : "No projects yet")
                    .foregroundStyle(Theme.muted).padding().rowStyle()
            }
            ForEach(rows) { entry in
                project(entry.host, entry.workspace).rowStyle()
            }
            if !work {
                actions.rowStyle()
                ForEach(mainSessions) { session in
                    HStack {
                        Text("Main session on \(session.host.name)").font(.footnote).foregroundStyle(Theme.muted)
                        Spacer()
                        menu(session.host, session.workspace)
                    }
                    .padding(.leading, 16).rowStyle()
                }
            }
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

    private func filter(_ title: String, _ value: Bool) -> some View {
        Button { pulls = value } label: {
            Text(title).frame(maxWidth: .infinity, minHeight: 44)
                .foregroundStyle(pulls == value ? Theme.brand : Theme.muted)
                .overlay(alignment: .bottom) {
                    if pulls == value { Rectangle().fill(Theme.brand).frame(height: 2) }
                }
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(pulls == value ? .isSelected : [])
    }

    private var computers: some View {
        VStack(alignment: .leading, spacing: 0) {
            let layout = size.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading)) : AnyLayout(HStackLayout())
            layout {
                Text(work ? "Filter" : "Recent").font(.subheadline.bold()).foregroundStyle(Theme.muted)
                if !size.isAccessibilitySize { Spacer() }
                if phone.computers.count > 1 { computerMenu }
            }

            Text("\(phone.computers.filter(\.online).count) of \(phone.computers.count) online")
                .font(.caption).foregroundStyle(Theme.muted)
            ForEach(phone.computers.filter { !$0.online }) { host in
                Label("\(host.name) / \(host.outdated ? "Update needed" : "Offline")", systemImage: "desktopcomputer")
                    .font(.footnote).foregroundStyle(Theme.muted).padding(.top, 8)
            }
        }.padding(.horizontal).padding(.vertical, 10)
    }

    private var computerMenu: some View {
        Menu {
            Button("All computers") { chosen = nil }
            ForEach(phone.computers) { host in
                Button(host.name) { chosen = host.id }.disabled(!host.online)
            }
        } label: {
            HStack {
                Text(chosen == nil ? "All computers" : shown.first?.name ?? "Computer")
                Image(systemName: "chevron.down").font(.system(size: 16))
            }.frame(minHeight: 44)
        }
        .buttonStyle(.borderless)
        .accessibilityIdentifier("computers")
    }

    private var actions: some View {
        VStack(spacing: 8) {
            Button(action: create) {
                Label("New workspace", systemImage: "plus").frame(maxWidth: .infinity)
            }
            .buttonStyle(.shell(.secondary))
            .accessibilityIdentifier("bar-new")
            let hosts = shown.filter {
                $0.online && $0.snapshot?.phoneChat == true && $0.snapshot?.accounts.contains(where: { !$0.hidden }) == true
            }
            if !hosts.isEmpty {
                Menu {
                    ForEach(hosts) { host in
                        Section(host.name) {
                            accounts(host, nil)
                        }
                    }
                } label: {
                    Label("New chat", systemImage: "bubble.left").frame(maxWidth: .infinity, minHeight: 44)
                }.buttonStyle(.borderless)
            }
        }.padding()
    }

    private func accounts(_ host: Computer, _ folder: String?) -> some View {
        ForEach(host.snapshot?.accounts.filter { !$0.hidden } ?? []) { account in
            Button(account.name) {
                run {
                    let tab = try await phone.startChat(on: host.id, account: account.id, folder: folder)
                    path.append(ChatRoute(computer: host.id, tab: tab))
                }
            }
        }
    }

    private func project(_ host: Computer, _ workspace: Workspace) -> some View {
        let tabs = workspace.tabIds.filter { host.snapshot?.tabs[$0]?.kind == "term" }
        let person = tabs.compactMap { host.snapshot?.companion(for: $0) }.first { !$0.main }
        return VStack(spacing: 0) {
            Hairline()
            HStack(spacing: 6) {
                Button {
                    if let id = person?.tab ?? tabs.first { path.append(ChatRoute(computer: host.id, tab: id)) }
                } label: {
                    HStack(spacing: 10) {
                        if workspace.parent != nil { Image(systemName: "arrow.turn.down.right").foregroundStyle(Theme.muted) }
                        if let person {
                            Figure(person: person)
                        } else if let id = tabs.first, let agent = host.snapshot?.tabs[id]?.agent {
                            ProviderIcon(provider: agent).frame(width: 38)
                        } else {
                            Image(systemName: workspace.task == true ? "checklist" : "terminal")
                                .font(.system(size: 20)).foregroundStyle(Theme.muted).frame(width: 38)
                        }
                        VStack(alignment: .leading, spacing: 4) {
                            Text(workspace.name).font(.headline)
                            Text([person?.name ?? workspace.startedBy, host.name].compactMap { $0 }.joined(separator: "  /  "))
                                .font(.footnote).foregroundStyle(Theme.muted)
                            if workspace.waiting > 0 {
                                Text("Waits for you").foregroundStyle(Theme.brand).font(.footnote)
                            } else if workspace.busy {
                                HStack { StatusDot(tone: .busy); Text("Working").font(.footnote) }
                            } else if let used = workspace.used {
                                Text(LimitText.age(used)).font(.caption).foregroundStyle(Theme.faint)
                            }
                        }
                        Spacer(minLength: 0)
                        if workspace.pinned == true { Image(systemName: "pin.fill").accessibilityLabel("Pinned") }
                    }
                    .padding(.vertical, 12).frame(minHeight: 68).contentShape(Rectangle())
                }
                .disabled(tabs.isEmpty).buttonStyle(.plain)
                .accessibilityIdentifier("tab-\(workspace.name)")
                menu(host, workspace)
            }
            .padding(.leading, 14)
            .opacity(workspace.used.map { Date().timeIntervalSince1970 - $0 > 604800 } == true && !workspace.busy && workspace.waiting == 0 ? 0.8 : 1)
            if let pr = workspace.pullRequest, let url = URL(string: pr.url), url.scheme == "https" {
                Link(destination: url) {
                    Label("#\(pr.number)  \(pr.status)", systemImage: "arrow.triangle.pull")
                        .foregroundStyle(pr.over == "merged" ? Color.purple : pr.over == "closed" ? Theme.danger : pr.draft ? Theme.muted : Theme.ok)
                        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                }.buttonStyle(.plain).padding(.leading, 62)
            }
            if tabs.count > 1 {
                ForEach(tabs, id: \.self) { id in
                    if let tab = host.snapshot?.tabs[id] {
                        Button {
                            path.append(ChatRoute(computer: host.id, tab: id))
                        } label: {
                            Label(tab.label, systemImage: "terminal").font(.subheadline)
                                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                        }.buttonStyle(.plain).padding(.leading, 62)
                    }
                }
            }
        }
    }

    private func menu(_ host: Computer, _ workspace: Workspace) -> some View {
        let computer = host.id
        return Menu {
            if host.snapshot?.phoneChat == true, host.snapshot?.accounts.contains(where: { !$0.hidden }) == true,
                let id = workspace.tabIds.first,
                let folder = host.snapshot?.tabs[id]?.cwd, !folder.isEmpty {
                Menu("New chat") { accounts(host, folder) }
            }
            if let pinned = workspace.pinned {
                Button(pinned ? "Unpin" : "Pin") {
                    run { try await phone.pin(computer, workspace.id, pinned: !pinned) }
                }
            }
            ForEach(workspace.tabIds, id: \.self) { id in
                if let tab = host.snapshot?.tabs[id], tab.kind == "term" {
                    Button("Close terminal: \(tab.label)", role: .destructive) {
                        close(id) { force in try await phone.closeTab(computer, id, force: force) }
                    }
                }
            }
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
