import ShellrunnerKit
import SwiftUI

struct RootView: View {
    @Environment(Phone.self) private var phone
    @Environment(Opened.self) private var opened
    @State private var path: [ChatRoute] = []
    @State private var link: PairingLink?

    var body: some View {
        if phone.isJoined {
            NavigationStack(path: $path) {
                ComputersView(path: $path)
                    .navigationDestination(for: ChatRoute.self) { ChatView(route: $0) }
            }
            .onChange(of: opened.chat) {
                guard let chat = opened.chat else { return }
                path = [chat]
                opened.chat = nil
            }
        } else {
            JoinView(link: $link)
                .onOpenURL { link = PairingLink(url: $0.absoluteString) }
        }
    }
}
