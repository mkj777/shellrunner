import ShellrunnerKit
import SwiftUI

struct ChatView: View {
    var route: ChatRoute
    @Environment(Phone.self) private var phone
    @State private var chat: Chat?
    @State private var draft = ""
    @State private var problem: String?

    private var computer: Computer? { phone.computers.first { $0.id == route.computer } }

    var body: some View {
        VStack(spacing: 0) {
            ScrollViewReader { scroll in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 10) {
                        ForEach(Array((chat?.items ?? []).enumerated()), id: \.offset) { _, item in
                            ItemView(item: item)
                        }
                        Color.clear.frame(height: 1).id("end")
                    }
                    .padding(12)
                }
                .defaultScrollAnchor(.bottom)
                .onChange(of: chat?.items) { scroll.scrollTo("end", anchor: .bottom) }
            }
            if let question = chat?.question { choices(question) }
            if chat?.busy == true {
                HStack(spacing: 6) {
                    ProgressView().controlSize(.mini)
                    Text("working").font(.caption).foregroundStyle(Theme.muted)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 12)
            }
            if let problem { Text(problem).font(.caption).foregroundStyle(Theme.warn) }
            keys
            input
        }
        .background(Theme.canvas)
        .foregroundStyle(Theme.ink)
        .navigationTitle(computer?.snapshot?.tabs[route.tab]?.label ?? "Terminal")
        .navigationBarTitleDisplayMode(.inline)
        // Opens the chat, and again if the computer was not reachable the first time.
        .task(id: computer?.online) {
            guard chat == nil, computer?.online == true else { return }
            run { chat = try await phone.chat(route.computer, route.tab) }
        }
    }

    private func choices(_ question: Question) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(question.text).font(Theme.mono)
            ForEach(question.choices, id: \.key) { choice in
                Button {
                    run { try await chat?.choose(choice) }
                } label: {
                    Text("\(choice.key). \(choice.label)").font(Theme.mono)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .buttonStyle(.bordered)
            }
        }
        .padding(12)
        .background(Theme.chrome)
    }

    private var keys: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack {
                key("Esc", .escape)
                key("Shift+Tab", .shiftTab)
                key("Ctrl+C", .interrupt)
                key("↑", .up)
                key("↓", .down)
                key("⏎", .enter)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
        }
    }

    private func key(_ label: String, _ key: Key) -> some View {
        Button(label) { run { try await chat?.press(key) } }
            .font(Theme.mono)
            .buttonStyle(.bordered)
            .controlSize(.small)
    }

    private var input: some View {
        HStack(alignment: .bottom) {
            TextField("Message", text: $draft, axis: .vertical)
                .lineLimit(1...6)
                .font(Theme.mono)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .padding(8)
                .background(Theme.field, in: RoundedRectangle(cornerRadius: 6))
                .accessibilityIdentifier("input")
            Button("Send", systemImage: "arrow.up") {
                let text = draft
                draft = ""
                run { try await chat?.send(text) }
            }
            .labelStyle(.iconOnly)
            .buttonStyle(.borderedProminent)
            .foregroundStyle(Theme.brandInk)
            .disabled(draft.isEmpty || chat == nil)
        }
        .padding([.horizontal, .bottom], 12)
    }

    private func run(_ action: @escaping () async throws -> Void) {
        problem = nil
        Task {
            do { try await action() } catch { problem = error.localizedDescription }
        }
    }
}

private struct ItemView: View {
    var item: ChatItem
    @State private var open = false

    var body: some View {
        switch item.role {
        case .user:
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text("❯").foregroundStyle(Theme.brand)
                Text(item.text).textSelection(.enabled)
            }
            .font(Theme.mono)
        case .agent:
            ForEach(Array(ChatBlock.parse(item.text).enumerated()), id: \.offset) { _, block in
                switch block {
                case .text(let text): Text(text).font(Theme.mono).textSelection(.enabled)
                case .code(let code), .table(let code): sideways(code)
                }
            }
        case .tool:
            VStack(alignment: .leading, spacing: 4) {
                Button {
                    open.toggle()
                } label: {
                    Text("● \(item.text)").lineLimit(1).font(Theme.mono).foregroundStyle(Theme.muted)
                }
                if open, let detail = item.detail { sideways(detail) }
            }
        case .output:
            Text(item.text).font(Theme.mono).textSelection(.enabled)
        }
    }

    private func sideways(_ text: String) -> some View {
        ScrollView(.horizontal) {
            Text(text).font(Theme.mono).textSelection(.enabled).fixedSize().padding(8)
        }
        .background(Theme.field, in: RoundedRectangle(cornerRadius: 6))
    }
}
