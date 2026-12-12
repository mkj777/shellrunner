import CoreImage.CIFilterBuiltins
import ShellrunnerKit
import SwiftUI

struct SettingsView: View {
    @Environment(Phone.self) private var phone
    @Environment(\.dismiss) private var dismiss
    @State private var invite: Invite?
    @State private var leaving = false
    @State private var problem: String?

    var body: some View {
        NavigationStack {
            Form {
                Section("Your group") {
                    Button("Invite a device") {
                        run { invite = try await phone.invite() }
                    }
                    if let invite {
                        if let image = qr(invite.url) {
                            Image(uiImage: image).interpolation(.none).resizable().scaledToFit()
                                .frame(maxWidth: 220).frame(maxWidth: .infinity)
                        }
                        LabeledContent("Address") { Text(invite.address).textSelection(.enabled) }
                        LabeledContent("Code") {
                            Text(invite.code).font(.title2.monospaced()).accessibilityIdentifier("invite-code")
                        }
                    }
                }
                Section {
                    Button("Leave group", role: .destructive) { leaving = true }
                }
                if let problem { Text(problem).foregroundStyle(Theme.warn) }
            }
            .graphite()
            .navigationTitle("Settings")
            .toolbar { Button("Done") { dismiss() } }
            .alert("Leave the group?", isPresented: $leaving) {
                Button("Leave", role: .destructive) { run { try await phone.leave() } }
                Button("Cancel", role: .cancel) {}
            }
        }
    }

    private func qr(_ text: String) -> UIImage? {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(text.utf8)
        guard let output = filter.outputImage?.transformed(by: .init(scaleX: 8, y: 8)),
            let image = CIContext().createCGImage(output, from: output.extent)
        else { return nil }
        return UIImage(cgImage: image)
    }

    private func run(_ action: @escaping () async throws -> Void) {
        problem = nil
        Task {
            do { try await action() } catch { problem = error.localizedDescription }
        }
    }
}
