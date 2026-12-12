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
        Form {
            Section {
                Text("Turn on Tailscale on this iPhone and sign in to the same Tailscale account as your computers.")
                Text("Then show a code on a computer (Settings, Devices, Add a device) and scan it.")
                    .foregroundStyle(Theme.muted)
            }
            if let notice = phone.notice {
                Section { Text(notice).foregroundStyle(Theme.warn) }
            }
            Section {
                if AVCaptureDevice.default(for: .video) == nil {
                    Text("This device has no camera.").foregroundStyle(Theme.muted)
                } else if camera == .denied || camera == .restricted {
                    Text("Allow shellrunner to use the camera in the iPhone's settings.")
                        .foregroundStyle(Theme.warn)
                } else {
                    Button("Scan QR code", systemImage: "qrcode.viewfinder") { scanning = true }
                        .disabled(joining)
                }
            }
            if joining { ProgressView() }
            if let problem { Text(problem).foregroundStyle(Theme.warn) }
        }
        .graphite()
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
