import SwiftUI

/// The mark of the provider an account or agent belongs to, as `src/ui/brand` draws it.
struct ProviderIcon: View {
    var provider: String
    @ScaledMetric private var size = 15

    private var asset: String {
        ["codex", "antigravity", "opencode"].contains(provider) ? provider : "claude"
    }

    private var name: String {
        ["codex": "Codex", "antigravity": "Antigravity", "opencode": "OpenCode"][provider] ?? "Claude"
    }

    var body: some View {
        Image(asset, label: Text(name))
            .resizable()
            .interpolation(.high)
            .scaledToFit()
            .foregroundStyle(Theme.ink)
            .frame(width: size, height: size)
    }
}
