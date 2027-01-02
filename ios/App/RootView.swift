import ShellrunnerKit
import SwiftUI

struct RootView: View {
    @Environment(Phone.self) private var phone
    @Environment(Opened.self) private var opened
    @State private var path: [ChatRoute] = []
    @State private var drafts: [ChatRoute: String] = [:]
    @State private var link: PairingLink?
    @State private var tab = Page.projects

    @State private var computer: String?
    @State private var asking = false
    @State private var problem: String?
    @State private var answering = false

    private enum Page: String { case projects = "Projects", work = "Work", limits = "Limits", settings = "Settings" }

    private var online: [Computer] { phone.computers.filter(\.online) }

    var body: some View {
        if phone.isJoined {
            NavigationStack(path: $path) {
                home
                    .toolbar(.hidden, for: .navigationBar)
                    .navigationDestination(for: ChatRoute.self) { route in
                        conversation(route)
                    }
            }
            .onChange(of: opened.chat, initial: true) {
                guard let chat = opened.chat else { return }
                show(chat)
                opened.chat = nil
            }
            .onChange(of: phone.computers.filter(\.online).map(\.id)) {
                if let computer, !online.contains(where: { $0.id == computer }) { self.computer = nil }
            }
            .sheet(isPresented: $answering) {
                CallsView().presentationBackground(Theme.canvas)
            }
            .confirmationDialog("Open a terminal on", isPresented: $asking, titleVisibility: .visible) {
                ForEach(online) { entry in
                    Button(entry.name) { open(on: entry.id) }
                }
            }
            .alert("That did not work", isPresented: .constant(problem != nil)) {
                Button("OK") { problem = nil }
            } message: {
                Text(problem ?? "")
            }
        } else {
            JoinView(link: $link)
                .onAppear {
                    drafts = [:]
                    path = []
                    computer = nil
                    tab = .projects
                }
                .onOpenURL { link = PairingLink(url: $0.absoluteString) }
        }
    }

    private func conversation(_ route: ChatRoute) -> some View {
        let draft = Binding<String>(
            get: { drafts[route] ?? "" },
            set: { drafts[route] = $0.isEmpty ? nil : $0 }
        )
        return ChatView(route: route, open: show, draft: draft).id(route)
    }

    private var home: some View {
        VStack(spacing: 0) {
            header
            if tab == .projects {
                CompanionStrip(computers: phone.computers.filter { computer == nil || computer == $0.id }, open: show)
            }
            if !phone.heldCalls.isEmpty && (tab == .projects || tab == .work) {
                CallsBanner(count: phone.heldCalls.count) { answering = true }
            }
            switch tab {
            case .settings: SettingsView()
            case .limits: LimitsView()
            case .work:
                if online.contains(where: { $0.snapshot?.phoneWork == true }) {
                    WorkView(preferred: computer)
                } else {
                    ComputersView(path: $path, chosen: $computer, work: true, create: newWorkspace)
                }
            case .projects:
                ComputersView(path: $path, chosen: $computer, work: false, create: newWorkspace)
            }
        }
        .background(Theme.canvas)
    }

    private var header: some View {
        HStack(spacing: 0) {
            if tab != .projects { page(.projects, "chevron.left", "workspaces") }
            Text(tab.rawValue).font(.largeTitle.bold()).foregroundStyle(Theme.ink)
                .accessibilityAddTraits(.isHeader)
            Spacer(minLength: 0)
            if tab == .projects {
                page(.work, "checklist", "work")
                page(.limits, "slider.horizontal.3", "limits")
                page(.settings, "gearshape", "settings")
            }
        }
        .padding(.leading, tab == .projects ? 18 : 4).padding(.trailing, 8)
        .frame(minHeight: 60)
        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
    }

    private func page(_ destination: Page, _ icon: String, _ id: String) -> some View {
        Button { tab = destination } label: {
            Image(systemName: icon).font(.system(size: 19))
                .frame(width: 44, height: 44).contentShape(Rectangle())
        }
        .foregroundStyle(Theme.inkSecondary)
        .accessibilityLabel(destination.rawValue)
        .accessibilityIdentifier("bar-\(id)")
    }

    private func newWorkspace() {
        switch NewTerminal(chosen: computer, online: online.map(\.id)) {
        case .open(let id): open(on: id)
        case .ask: asking = true
        case .unreachable: problem = HostError.unreachable.localizedDescription
        }
    }

    private func open(on id: String) {
        Task {
            do {
                let tab = try await phone.newWorkspace(on: id)
                show(ChatRoute(computer: id, tab: tab))
            } catch {
                problem = error.localizedDescription
            }
        }
    }

    private func show(_ chat: ChatRoute) {
        tab = .projects
        path = [chat]
    }
}
