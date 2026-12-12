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

    private enum Page { case workspaces, new, settings }

    private var online: [Computer] { phone.computers.filter(\.online) }

    /// "New workspace" is a button in the tab bar, not a page.
    private var page: Binding<Page> {
        Binding(get: { tab }, set: { if $0 == .new { newWorkspace() } else { tab = $0 } })
    }

    var body: some View {
        if phone.isJoined {
            NavigationStack(path: $path) {
                TabView(selection: page) {
                    ComputersView(path: $path, chosen: $computer)
                        .tabItem { Label("Workspaces", systemImage: "rectangle.stack") }
                        .tag(Page.workspaces)
                    Color.clear
                        .tabItem { Label("New workspace", systemImage: "terminal") }
                        .tag(Page.new)
                    SettingsView()
                        .tabItem { Label("Settings", systemImage: "gearshape") }
                        .tag(Page.settings)
                }
                .navigationTitle(tab == .settings ? "Settings" : "shellrunner")
                .navigationDestination(for: ChatRoute.self) { ChatView(route: $0) }
            }
            .onChange(of: opened.chat) {
                guard let chat = opened.chat else { return }
                show(chat)
                opened.chat = nil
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
