import AVFoundation
import ShellrunnerKit
import SwiftUI

struct JoinView: View {
    /// A link the camera app opened, joined right away.
    @Binding var link: PairingLink?
    @Environment(Phone.self) private var phone
    @State private var address = ""
    @State private var code = ""
    @State private var problem: String?
    @State private var joining = false
    @State private var scanning = false

    var body: some View {
        Form {
            Section {
                Text("Turn on Tailscale on this iPhone and sign in to the same Tailscale account as your computers.")
                Text("Then show a code on a computer: Settings, Devices, Add a device.")
                    .foregroundStyle(Theme.muted)
            }
            if let notice = phone.notice {
                Section { Text(notice).foregroundStyle(Theme.warn) }
            }
            if AVCaptureDevice.default(for: .video) != nil {
                Section {
                    Button("Scan QR code", systemImage: "qrcode.viewfinder") { scanning = true }
                }
            }
            Section("Or type it") {
                TextField("Tailscale address of the computer", text: $address)
                    .keyboardType(.URL)
                    .accessibilityIdentifier("address")
                TextField("6-digit code", text: $code)
                    .keyboardType(.numbersAndPunctuation)
                    .accessibilityIdentifier("code")
                Button("Join") {
                    if let typed = PairingLink(address: address, code: code) {
                        join(typed)
                    } else {
                        problem = "Enter the address and the 6 digits the computer shows."
                    }
                }
                .disabled(joining)
            }
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            if joining { ProgressView() }
            if let problem { Text(problem).foregroundStyle(Theme.warn) }
        }
        .graphite()
        .onChange(of: link, initial: true) {
            guard let next = link else { return }
            link = nil
            join(next)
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
