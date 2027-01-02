import CoreImage.CIFilterBuiltins
import ShellrunnerKit
import SwiftUI

struct SettingsView: View {
    @Environment(Phone.self) private var phone
    @State private var invite: Invite?
    @State private var editing: Computer?
    @State private var leaving = false
    @State private var problem: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(phone.computers) { computer in
                    if computer.online, computer.snapshot?.phoneChat == true,
                        let main = computer.snapshot?.companions?.first(where: \.main) {
                        SectionLabel("Main companion", trailing: computer.name)
                        Button { editing = computer } label: {
                            HStack {
                                Figure(person: main, size: 46)
                                Text(main.name).font(.headline).foregroundStyle(Theme.ink)
                                Spacer()
                                Text("Customize")
                            }.padding(.horizontal)
                        }
                    }
                }
                SectionLabel("Your group")
                VStack(alignment: .leading, spacing: Theme.Space.s3) {
                    ForEach(phone.computers) { computer in
                        HStack {
                            Image(systemName: "desktopcomputer")
                            Text(computer.name)
                            Spacer()
                            StatusDot(tone: computer.online ? .ok : .off)
                            Text(computer.online ? "Online" : "Offline").foregroundStyle(Theme.muted)
                        }.frame(minHeight: 44)
                        Hairline()
                    }
                    Button {
                        run { invite = try await phone.invite() }
                    } label: {
                        Label("Invite a device", systemImage: "plus").frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.shell(.secondary))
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
                    Button("Leave group") { leaving = true }
                        .buttonStyle(.shell(.danger)).frame(maxWidth: .infinity)
                }
                .padding(.horizontal, Theme.Space.s4)
                if let problem { Notice(text: problem) }
            }
        }
        .background(Theme.canvas)
        .scrollDismissesKeyboard(.interactively)
        .sheet(item: $editing) { computer in
            if let main = computer.snapshot?.companions?.first(where: \.main) {
                IdentityEditor(computer: computer.id, person: main)
            }
        }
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
