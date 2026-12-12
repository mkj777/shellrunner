import ShellrunnerKit
import SwiftUI

struct RootView: View {
    @Environment(Phone.self) private var phone
    @Environment(Opened.self) private var opened
    @State private var path: [ChatRoute] = []
    @State private var link: PairingLink?
    @State private var tab = Page.workspaces

    private enum Page { case workspaces, new, settings }

    var body: some View {
        if phone.isJoined {
            TabView(selection: $tab) {
                NavigationStack(path: $path) {
                    ComputersView(path: $path)
                        .navigationDestination(for: ChatRoute.self) {
                            ChatView(route: $0).toolbar(.hidden, for: .tabBar)
                        }
                }
                .tabItem { Label("Workspaces", systemImage: "rectangle.stack") }
                .tag(Page.workspaces)
                NewWorkspaceView { show($0) }
                    .tabItem { Label("New workspace", systemImage: "terminal") }
                    .tag(Page.new)
                SettingsView()
                    .tabItem { Label("Settings", systemImage: "gearshape") }
                    .tag(Page.settings)
            }
            .onChange(of: opened.chat) {
                guard let chat = opened.chat else { return }
                show(chat)
                opened.chat = nil
            }
        } else {
            JoinView(link: $link)
                .onOpenURL { link = PairingLink(url: $0.absoluteString) }
        }
    }

    private func show(_ chat: ChatRoute) {
        tab = .workspaces
        path = [chat]
    }
}
