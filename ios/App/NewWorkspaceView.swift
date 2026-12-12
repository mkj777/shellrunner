import ShellrunnerKit
import SwiftUI

struct NewWorkspaceView: View {
    var opened: (ChatRoute) -> Void
    @Environment(Phone.self) private var phone
    @State private var chosen = ""
    @State private var folder = ""
    @State private var account = ""
    @State private var problem: String?

    private var online: [Computer] { phone.computers.filter(\.online) }
    private var computer: Computer? { online.first { $0.id == chosen } ?? online.first }

    private var accounts: [Account] {
        computer?.snapshot?.accounts.filter { $0.kind == "claude" && !$0.hidden } ?? []
    }

    /// Only an account the user tapped counts.
    private var picked: String? { accounts.first { $0.id == account }?.id }

    var body: some View {
        NavigationStack {
            Form {
                if let computer {
                    if online.count > 1 {
                        Picker("Computer", selection: Binding(get: { computer.id }, set: { chosen = $0; account = "" })) {
                            ForEach(online) { Text($0.name).tag($0.id) }
                        }
                    }
                    Section("Account") {
                        ForEach(accounts) { entry in
                            Button {
                                account = entry.id
                            } label: {
                                HStack(spacing: 10) {
                                    ProviderIcon(provider: entry.kind)
                                    Text(entry.name).foregroundStyle(Theme.ink)
                                    Spacer()
                                    if picked == entry.id { Image(systemName: "checkmark") }
                                }
                            }
                            .accessibilityIdentifier("account-\(entry.id)")
                        }
                    }
                    Section("Folder") {
                        TextField("Path on the computer", text: $folder)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .accessibilityIdentifier("folder")
                        ForEach(computer.snapshot?.folders ?? [], id: \.self) { path in
                            Button(path) { folder = path }.font(Theme.mono)
                        }
                    }
                } else {
                    Text(HostError.unreachable.localizedDescription).foregroundStyle(Theme.warn)
                }
                if let problem { Text(problem).foregroundStyle(Theme.warn) }
            }
            .graphite()
            .navigationTitle("New workspace")
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Open") { open() }.disabled(picked == nil)
                }
            }
        }
    }

    private func open() {
        guard let computer, let picked else { return }
        problem = nil
        Task {
            do {
                let tab = try await phone.newWorkspace(
                    on: computer.id, folder: folder.isEmpty ? nil : folder, account: picked)
                folder = ""
                account = ""
                opened(ChatRoute(computer: computer.id, tab: tab))
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}
