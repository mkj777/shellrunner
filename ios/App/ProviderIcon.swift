import SwiftUI

/// The mark of the provider an account or agent belongs to, as `src/ui/brand` draws it.
struct ProviderIcon: View {
    var provider: String
    @ScaledMetric private var size = 15

    var body: some View {
        Image(provider == "codex" ? "codex" : "claude", label: Text(provider == "codex" ? "Codex" : "Claude"))
            .resizable()
            .scaledToFit()
            .foregroundStyle(Theme.ink)
            .frame(width: size, height: size)
    }
}
