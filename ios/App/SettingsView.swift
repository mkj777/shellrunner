import CoreImage.CIFilterBuiltins
import ShellrunnerKit
import SwiftUI

struct SettingsView: View {
    @Environment(Phone.self) private var phone
    @State private var invite: Invite?
    @State private var leaving = false
    @State private var problem: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                SectionLabel("Default folder").padding(.top, Theme.Space.s4)
                VStack(alignment: .leading, spacing: Theme.Space.s4) {
                    ForEach(phone.computers) { DefaultFolder(computer: $0) }
                    Text("New workspaces start here; empty means the home folder.")
                        .font(Theme.Text.sm).foregroundStyle(Theme.muted)
                }
                .padding(.horizontal, Theme.Space.s4)

                Hairline().padding(.top, Theme.Space.s5)
                SectionLabel("Your group")
                VStack(alignment: .leading, spacing: Theme.Space.s3) {
                    HStack(spacing: Theme.Space.s2) {
                        Button("Invite a device") {
                            run { invite = try await phone.invite() }
                        }
                        .buttonStyle(.shell(.secondary))
                        Button("Leave group") { leaving = true }
                            .buttonStyle(.shell(.danger))
                    }
                    if let invite {
                        if let image = qr(invite.url) {
                            Image(uiImage: image).interpolation(.none).resizable().scaledToFit()
                                .padding(Theme.Space.s3).background(.white, in: RoundedRectangle(cornerRadius: Theme.Radius.md))
                                .frame(maxWidth: 220).frame(maxWidth: .infinity)
                        }
                        Text(invite.code).font(.system(.title, design: .monospaced).weight(.semibold))
                            .tracking(4).foregroundStyle(Theme.brand)
                            .frame(maxWidth: .infinity)
                            .accessibilityIdentifier("invite-code")
                    }
                }
                .padding(.horizontal, Theme.Space.s4)
                if let problem { Notice(text: problem) }
            }
        }
        .background(Theme.canvas)
        .scrollDismissesKeyboard(.interactively)
        .alert("Leave the group?", isPresented: $leaving) {
            Button("Leave", role: .destructive) { run { try await phone.leave() } }
            Button("Cancel", role: .cancel) {}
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
        VStack(alignment: .leading, spacing: Theme.Space.s2) {
            HStack(spacing: Theme.Space.s2) {
                StatusDot(tone: computer.online ? .ok : .off)
                Text(computer.name).font(Theme.Text.xs).foregroundStyle(Theme.muted)
            }
            ShellField(placeholder: "Path on the computer", text: $folder, id: "folder-\(computer.name)")
                .submitLabel(.done)
        }
    }
}
