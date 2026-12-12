import CoreImage.CIFilterBuiltins
import ShellrunnerKit
import SwiftUI

struct SettingsView: View {
    @Environment(Phone.self) private var phone
    @State private var invite: Invite?
    @State private var leaving = false
    @State private var problem: String?

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    ForEach(phone.computers) { DefaultFolder(computer: $0) }
                } header: {
                    Text("Default folder")
                } footer: {
                    Text("New workspaces start here; empty means the home folder.")
                }
                Section("Your group") {
                    Button("Invite a device") {
                        run { invite = try await phone.invite() }
                    }
                    if let invite {
                        if let image = qr(invite.url) {
                            Image(uiImage: image).interpolation(.none).resizable().scaledToFit()
                                .frame(maxWidth: 220).frame(maxWidth: .infinity)
                        }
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
            .scrollDismissesKeyboard(.interactively)
            .navigationTitle("Settings")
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

/// The folder a computer's new workspaces start in.
struct DefaultFolder: View {
    static func key(_ computer: String) -> String { "folder.\(computer)" }

    var computer: Computer
    @AppStorage private var folder: String

    init(computer: Computer) {
        self.computer = computer
        _folder = AppStorage(wrappedValue: "", Self.key(computer.id))
    }

    var body: some View {
        LabeledContent(computer.name) {
            TextField("Path on the computer", text: $folder)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.done)
                .font(Theme.mono)
                .multilineTextAlignment(.trailing)
                .accessibilityIdentifier("folder")
        }
    }
}
