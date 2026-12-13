import ShellrunnerKit
import SwiftUI

struct ChatView: View {
    var route: ChatRoute
    @Environment(Phone.self) private var phone
    @Environment(\.dismiss) private var dismiss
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
                    .padding(Theme.Space.s4)
                }
                .defaultScrollAnchor(.bottom)
                .onChange(of: chat?.items) { scroll.scrollTo("end", anchor: .bottom) }
            }
            if let question = chat?.question { choices(question) }
            if chat?.busy == true {
                HStack(spacing: 8) {
                    StatusDot(tone: .busy)
                    Text("working").font(Theme.Text.xs).foregroundStyle(Theme.muted)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, Theme.Space.s4).padding(.vertical, Theme.Space.s2)
            }
            if let problem { Notice(text: problem) }
            keys
            input
        }
        .background(Theme.canvas)
        .foregroundStyle(Theme.ink)
        .safeAreaInset(edge: .top, spacing: 0) { header }
        .toolbar(.hidden, for: .navigationBar)
        // Opens the chat, and again if the computer was not reachable the first time.
        .task(id: computer?.online) {
            guard chat == nil, computer?.online == true else { return }
            run { chat = try await phone.chat(route.computer, route.tab) }
        }
    }

    private var header: some View {
        VStack(spacing: 0) {
            HStack(spacing: Theme.Space.s2) {
                Button { dismiss() } label: {
                    Image(systemName: "chevron.left").font(.system(size: 17, weight: .semibold))
                        .foregroundStyle(Theme.ink).frame(width: Theme.touch, height: Theme.touch)
                        .contentShape(Rectangle())
                }
                .accessibilityLabel("Back")
                VStack(alignment: .leading, spacing: 1) {
                    Text(computer?.snapshot?.tabs[route.tab]?.label ?? "Terminal")
                        .font(Theme.Text.monoBase.weight(.semibold)).foregroundStyle(Theme.ink).lineLimit(1)
                    HStack(spacing: 5) {
                        StatusDot(tone: computer?.online == true ? .ok : .off)
                        Text(computer?.name ?? "").font(Theme.Text.micro).foregroundStyle(Theme.muted)
                    }
                }
                Spacer()
            }
            .padding(.trailing, Theme.Space.s4)
            Hairline()
        }
        .background(Theme.chrome)
    }

    private func choices(_ question: Question) -> some View {
        VStack(alignment: .leading, spacing: Theme.Space.s2) {
            Hairline(strong: true)
            Text(question.text).font(Theme.Text.monoBase).padding(.top, Theme.Space.s2)
            ForEach(question.choices, id: \.key) { choice in
                Button {
                    run { try await chat?.choose(choice) }
                } label: {
                    Text("\(choice.key). \(choice.label)").font(Theme.Text.monoBase)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .buttonStyle(.shell(.secondary))
            }
        }
        .padding(.horizontal, Theme.Space.s4).padding(.bottom, Theme.Space.s3)
        .background(Theme.chrome)
    }

    private var keys: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: Theme.Space.s2) {
                key("Esc", .escape)
                key("Shift+Tab", .shiftTab)
                key("Ctrl+C", .interrupt)
                key("↑", .up)
                key("↓", .down)
                key("⏎", .enter)
            }
            .padding(.horizontal, Theme.Space.s4)
        }
        .background(Theme.chrome)
        .overlay(alignment: .top) { Hairline() }
    }

    private func key(_ label: String, _ key: Key) -> some View {
        KeyCap(label: label) { run { try await chat?.press(key) } }
    }

    private var input: some View {
        HStack(alignment: .bottom, spacing: Theme.Space.s2) {
            Text("❯").font(Theme.Text.monoBase).foregroundStyle(Theme.brand).frame(minHeight: Theme.touch)
            TextField("Message", text: $draft, axis: .vertical)
                .lineLimit(1...6)
                .font(Theme.Text.monoBase)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .padding(.vertical, 11)
                .accessibilityIdentifier("input")
            Button {
                let text = draft
                draft = ""
                run { try await chat?.send(text) }
            } label: {
                Image(systemName: "arrow.up").font(.system(size: 16, weight: .bold))
                    .foregroundStyle(Theme.brandInk)
                    .frame(width: Theme.touch, height: Theme.touch)
                    .background(Theme.brand, in: RoundedRectangle(cornerRadius: Theme.Radius.sm))
            }
            .buttonStyle(.plain)
            .opacity(draft.isEmpty || chat == nil ? 0.35 : 1)
            .disabled(draft.isEmpty || chat == nil)
            .accessibilityLabel("Send")
        }
        .padding(.horizontal, Theme.Space.s4).padding(.vertical, Theme.Space.s2)
        .background(Theme.chrome)
        .overlay(alignment: .top) { Hairline() }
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
                case .text(let text): Text(text).font(Theme.Text.monoBase).textSelection(.enabled)
                case .code(let code), .table(let code): sideways(code)
                }
            }
        case .tool:
            VStack(alignment: .leading, spacing: 4) {
                Button {
                    open.toggle()
                } label: {
                    Text("▸ \(item.text)").lineLimit(1).font(Theme.mono).foregroundStyle(Theme.muted)
                }
                if open, let detail = item.detail { sideways(detail) }
            }
        case .output:
            Text(item.text).font(Theme.mono).textSelection(.enabled)
        }
    }

    private func sideways(_ text: String) -> some View {
        ScrollView(.horizontal) {
            Text(text).font(Theme.Text.monoBase).textSelection(.enabled).fixedSize().padding(8)
        }
        .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.sm))
        .overlay(RoundedRectangle(cornerRadius: Theme.Radius.sm).stroke(Theme.line))
    }
}
