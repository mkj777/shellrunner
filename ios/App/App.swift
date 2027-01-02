import Network
import ShellrunnerKit
import SwiftUI
import UserNotifications

/// The chat a tapped notification asks for.
@MainActor @Observable
final class Opened: NSObject, UNUserNotificationCenterDelegate {
    var chat: ChatRoute?

    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse
    ) async {
        let info = response.notification.request.content.userInfo
        guard let computer = info["computer"] as? String, let tab = info["tab"] as? String else { return }
        await MainActor.run { chat = ChatRoute(computer: computer, tab: tab) }
    }
}

@main
struct ShellrunnerApp: App {
    @State private var phone = Phone(store: KeychainStore(), name: UIDevice.current.name)
    @State private var opened = Opened()
    @Environment(\.scenePhase) private var phase

    init() {
        let defaults = UserDefaults.standard
        for key in defaults.dictionaryRepresentation().keys where key.hasPrefix("folder.") {
            defaults.removeObject(forKey: key)
        }
    }

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(phone)
                .environment(opened)
                .tint(Theme.brand)
                .onAppear {
                    UNUserNotificationCenter.current().delegate = opened
                    PushKey.createIfMissing()
                }
                .task { await followNetwork() }
        }
        .onChange(of: phase, initial: true) {
            switch phase {
            case .active: phone.reconnect()
            case .background: phone.stop()
            default: break
            }
        }
    }

    private func followNetwork() async {
        let paths = AsyncStream<String> { continuation in
            let monitor = NWPathMonitor()
            monitor.pathUpdateHandler = { path in
                continuation.yield(path.availableInterfaces.map(\.name).joined(separator: ","))
            }
            continuation.onTermination = { _ in monitor.cancel() }
            monitor.start(queue: .global())
        }
        var last: String?
        for await path in paths {
            if last != nil, last != path, phase == .active { phone.reconnect() }
            last = path
        }
    }
}

/// Keeps the swipe from the edge that goes back, although the navigation bar is hidden.
extension UINavigationController: @retroactive UIGestureRecognizerDelegate {
    override open func viewDidLoad() {
        super.viewDidLoad()
        interactivePopGestureRecognizer?.delegate = self
    }

    public func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
        viewControllers.count > 1
    }
}
