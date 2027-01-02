import AVFoundation
import ShellrunnerKit
import SwiftUI

struct JoinView: View {
    /// A link the camera app opened, joined once it is confirmed.
    @Binding var link: PairingLink?
    @Environment(Phone.self) private var phone
    @State private var problem: String?
    @State private var joining = false
    @State private var scanning = false

    private var camera: AVAuthorizationStatus { AVCaptureDevice.authorizationStatus(for: .video) }

    var body: some View {
        GeometryReader { screen in
            ScrollView { content.frame(minHeight: screen.size.height) }
        }
        .background(Theme.canvas)
        .alert(
            "Join the group of \(link?.name ?? "")?", isPresented: .constant(link != nil), presenting: link
        ) { asked in
            Button("Join") {
                link = nil
                join(asked)
            }
            Button("Cancel", role: .cancel) { link = nil }
        }
        .sheet(isPresented: $scanning) {
            ScannerView { found in
                guard let scanned = PairingLink(url: found) else { return }
                scanning = false
                join(scanned)
            }
            .ignoresSafeArea()
        }
    }

    private var content: some View {
        VStack(alignment: .leading, spacing: 0) {
            Spacer()
            Wordmark(large: true).padding(.horizontal, Theme.Space.s4)
            Text("Your projects, chats and terminals in one place.")
                .font(Theme.Text.lg).foregroundStyle(Theme.inkSecondary).fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, Theme.Space.s4).padding(.top, Theme.Space.s3)
            Spacer()
            Text("Connect a computer").font(.title.bold()).padding()
            VStack(alignment: .leading, spacing: Theme.Space.s3) {
                step("1", "Turn on Tailscale on this iPhone and sign in to the same Tailscale account as your computers.")
                step("2", "Then show a code on a computer (Settings, Devices, Add a device) and scan it.")
            }
            .padding(.horizontal, Theme.Space.s4)
            if let notice = phone.notice { Notice(text: notice).padding(.top, Theme.Space.s3) }
            if let problem { Notice(text: problem) }
            Group {
                if AVCaptureDevice.default(for: .video) == nil {
                    Text("This device has no camera.").font(Theme.Text.sm).foregroundStyle(Theme.muted)
                } else if camera == .denied || camera == .restricted {
                    Text("Allow shellrunner to use the camera in the iPhone's settings.")
                        .font(Theme.Text.sm).foregroundStyle(Theme.warn)
                } else {
                    Button { scanning = true } label: {
                        Label("Scan QR code", systemImage: "qrcode.viewfinder").frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.shell(.primary))
                    .disabled(joining)
                }
            }
            .padding(Theme.Space.s4)
            if joining { ProgressView().frame(maxWidth: .infinity).padding(.bottom, Theme.Space.s4) }
        }
    }

    private func step(_ number: String, _ text: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Theme.Space.s3) {
            Text(number).font(.headline).foregroundStyle(Theme.brand).frame(width: 32, height: 32).background(Theme.field, in: Circle())
            Text(text).font(Theme.Text.base).foregroundStyle(Theme.ink).fixedSize(horizontal: false, vertical: true)
        }
    }

    private func join(_ link: PairingLink) {
        guard !joining else { return }
        joining = true
        problem = nil
        Task {
            do {
                try await phone.join(link)
            } catch {
                problem = error.localizedDescription
            }
            joining = false
        }
    }
}
