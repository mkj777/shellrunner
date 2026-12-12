import ShellrunnerKit
import SwiftUI

struct NewWorkspaceView: View {
    var computer: String
    var opened: (String) -> Void
    @Environment(Phone.self) private var phone
    @Environment(\.dismiss) private var dismiss
    @State private var folder = ""
    @State private var account = ""
    @State private var problem: String?

    private var snapshot: Snapshot? { phone.computers.first { $0.id == computer }?.snapshot }

    var body: some View {
        NavigationStack {
            Form {
                Section("Folder") {
                    TextField("Path on the computer", text: $folder)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .accessibilityIdentifier("folder")
                    ForEach(snapshot?.folders ?? [], id: \.self) { path in
                        Button(path) { folder = path }.font(Theme.mono)
                    }
                }
                Picker("Account", selection: $account) {
                    Text("Default").tag("")
                    ForEach(snapshot?.accounts.filter { $0.kind == "claude" && !$0.hidden } ?? []) {
                        Text($0.name).tag($0.id)
                    }
                }
                if let problem { Text(problem).foregroundStyle(Theme.warn) }
            }
            .graphite()
            .navigationTitle("New workspace")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) { Button("Open") { open() } }
            }
        }
    }

    private func open() {
        Task {
            do {
                let tab = try await phone.newWorkspace(
                    on: computer, folder: folder.isEmpty ? nil : folder,
                    account: account.isEmpty ? nil : account)
                dismiss()
                opened(tab)
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}
