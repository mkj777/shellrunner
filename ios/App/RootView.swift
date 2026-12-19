import ShellrunnerKit
import SwiftUI

struct RootView: View {
    @Environment(Phone.self) private var phone
    @Environment(Opened.self) private var opened
    @State private var path: [ChatRoute] = []
    @State private var link: PairingLink?
    @State private var tab = Page.workspaces

    @State private var computer: String?
    @State private var asking = false
    @State private var problem: String?
    @State private var approving = false

    private enum Page { case workspaces, settings }

    private var online: [Computer] { phone.computers.filter(\.online) }

    private var items: [ShellTabBar<Page>.Item] {
        [
            .init(id: "workspaces", label: "Workspaces", icon: "square.stack.3d.up", page: .workspaces),
            .init(id: "new", label: "New workspace", icon: "plus", page: nil),
            .init(id: "settings", label: "Settings", icon: "slider.horizontal.3", page: .settings),
        ]
    }

    var body: some View {
        if phone.isJoined {
            NavigationStack(path: $path) {
                VStack(spacing: 0) {
                    header
                    if !phone.openApprovals.isEmpty {
                        ApprovalsBanner(count: phone.openApprovals.count) { approving = true }
                        Hairline()
                    }
                    switch tab {
                    case .settings: SettingsView()
                    default: ComputersView(path: $path, chosen: $computer)
                    }
                }
                .background(Theme.canvas)
                .safeAreaInset(edge: .bottom, spacing: 0) {
                    ShellTabBar(items: items, selection: tab) { item in
                        if let page = item.page { tab = page } else { newWorkspace() }
                    }
                    .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
                }
                .toolbar(.hidden, for: .navigationBar)
                .navigationDestination(for: ChatRoute.self) { ChatView(route: $0) }
            }
            .onChange(of: opened.chat) {
                guard let chat = opened.chat else { return }
                show(chat)
                opened.chat = nil
            }
            .sheet(isPresented: $approving) {
                ApprovalsView().presentationBackground(Theme.canvas)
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
                .onOpenURL { link = PairingLink(url: $0.absoluteString) }
        }
    }

    private var header: some View {
        VStack(spacing: 0) {
            HStack {
                Wordmark()
                Spacer()
                Text(tab == .settings ? "Settings" : "\(online.count) of \(phone.computers.count) online")
                    .font(Theme.Text.micro).textCase(.uppercase).tracking(0.9).foregroundStyle(Theme.muted)
            }
            .padding(.horizontal, Theme.Space.s4)
            .frame(height: Theme.touch)
            Hairline()
        }
        .background(Theme.chrome)
        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
    }

    private func newWorkspace() {
        switch NewTerminal(chosen: computer, online: online.map(\.id)) {
        case .open(let id): open(on: id)
        case .ask: asking = true
        case .unreachable: problem = HostError.unreachable.localizedDescription
        }
    }

    private func open(on id: String) {
        let folder = UserDefaults.standard.string(forKey: DefaultFolder.key(id)) ?? ""
        Task {
            do {
                let tab = try await phone.newWorkspace(on: id, folder: folder.isEmpty ? nil : folder, account: nil)
                show(ChatRoute(computer: id, tab: tab))
            } catch {
                problem = error.localizedDescription
            }
        }
    }

    private func show(_ chat: ChatRoute) {
        tab = .workspaces
        path = [chat]
    }
}
