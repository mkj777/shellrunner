import ShellrunnerKit
import UserNotifications

/// Puts the decrypted computer, workspace and event into a notification.
final class NotificationService: UNNotificationServiceExtension {
    override func didReceive(
        _ request: UNNotificationRequest,
        withContentHandler contentHandler: @escaping (UNNotificationContent) -> Void
    ) {
        guard let shown = request.content.mutableCopy() as? UNMutableNotificationContent,
            let sealed = request.content.userInfo["content"] as? String, let key = PushKey.load(),
            let content = try? PushCrypto.open(sealed, key: key)
        else { return contentHandler(request.content) }
        shown.title = content.title
        shown.body = content.body
        shown.userInfo["tab"] = content.tab
        shown.userInfo["computer"] = content.computerId
        contentHandler(shown)
    }
}
