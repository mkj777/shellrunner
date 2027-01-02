import ShellrunnerKit
import SwiftUI

struct ChatView: View {
    var route: ChatRoute
    let open: (ChatRoute) -> Void
    @State private var models: [ChatModel] = []
    @State private var edit = false
    @State private var showKeys = false
    @State private var showWork = false
    @State private var fresh = false
    @State private var sending = false
    @FocusState private var typing: Bool
    @Environment(\.dynamicTypeSize) private var size
    private var person: Companion? { computer?.snapshot?.companion(for: route.tab) }
    private var managed: Bool { computer?.snapshot?.phoneChat == true && person != nil }
    private var ready: Bool { computer?.online == true && chat != nil }
    @Environment(Phone.self) private var phone
    @Environment(\.dismiss) private var dismiss
    @State private var chat: Chat?
    @Binding var draft: String
    @State private var problem: String?

    private var computer: Computer? { phone.computers.first { $0.id == route.computer } }

    var body: some View {
        VStack(spacing: 0) {
            if !typing && !size.isAccessibilitySize {
                CompanionStrip(computers: phone.computers, current: route, open: open)
            }
            if let person, computer?.snapshot?.phoneWork == true, !typing {
                HStack(spacing: 0) {
                    chatTab("Chat", false)
                    chatTab(person.main ? "Delegated tasks" : "Work", true)
                }
                Hairline()
            }
            if showWork, let person, computer?.snapshot?.phoneWork == true {
                WorkView(preferred: route.computer, person: person)
            } else {
                conversation
            }
        }
        .background(Theme.canvas)
        .foregroundStyle(Theme.ink)
        .safeAreaInset(edge: .top, spacing: 0) { header }
        .sheet(isPresented: $edit) {
            if let person { IdentityEditor(computer: route.computer, person: person) }
        }
        .confirmationDialog("Start a fresh chat? This replaces the current conversation.", isPresented: $fresh, titleVisibility: .visible) {
            if let person {
                Button("Start fresh", role: .destructive) { run { try await chat?.fresh(person.id) } }
            }
        }
        .toolbar(.hidden, for: .navigationBar)
        .task(id: ready && managed) {
            if ready && managed { models = (try? await phone.chatModels(route.computer)) ?? [] }
        }
        .task(id: computer?.online) {
            guard chat == nil, computer?.online == true else { return }
            do { chat = try await phone.chat(route.computer, route.tab) }
            catch { problem = error.localizedDescription }
        }
    }

    private func chatTab(_ label: String, _ work: Bool) -> some View {
        Button { showWork = work } label: {
            Text(label).font(.subheadline.weight(.medium))
                .frame(maxWidth: .infinity, minHeight: 44)
                .foregroundStyle(work == showWork ? Theme.brand : Theme.muted)
                .overlay(alignment: .bottom) {
                    if work == showWork { Rectangle().fill(Theme.brand).frame(height: 2) }
                }.contentShape(Rectangle())
        }.accessibilityAddTraits(work == showWork ? .isSelected : [])
    }

    private var conversation: some View {
        VStack(spacing: 0) {
            if computer?.online != true { Notice(text: "Computer offline. Reconnecting…") }
            ScrollViewReader { scroll in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 10) {
                        if chat?.items.isEmpty == true {
                            Text(person.map { "Message \($0.name) to begin." } ?? "Waiting for output…")
                                .foregroundStyle(Theme.muted)
                        }
                        ForEach(Array((chat?.items ?? []).enumerated()), id: \.offset) { _, item in
                            ItemView(item: item, person: person)
                        }
                        ForEach(Array((chat?.pending ?? []).enumerated()), id: \.offset) { _, text in
                            Text(text).foregroundStyle(Theme.muted).frame(maxWidth: .infinity, alignment: .trailing)
                            Text("Sending…").font(.caption).foregroundStyle(Theme.muted)
                        }
                        if let note = chat?.note { Notice(text: note).textSelection(.enabled) }
                        Color.clear.frame(height: 1).id("end")
                    }
                    .padding(Theme.Space.s4)
                }
                .onChange(of: chat?.pending) { scroll.scrollTo("end") }
                .onChange(of: chat?.items) { scroll.scrollTo("end") }
            }
            if let question = chat?.question, ready {
                ViewThatFits(in: .vertical) {
                    choices(question).fixedSize(horizontal: false, vertical: true)
                    ScrollView { choices(question) }.frame(maxHeight: 200)
                }
            }
            if chat?.busy == true {
                HStack(spacing: 8) {
                    StatusDot(tone: .busy)
                    Text("working").font(Theme.Text.xs).foregroundStyle(Theme.muted)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, Theme.Space.s4).padding(.vertical, Theme.Space.s2)
            }
            if let problem {
                ScrollView { Notice(text: problem) }.frame(maxHeight: 90)
            }
            if ready && (showKeys || person == nil) { keys }
            input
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
                if let person { Figure(person: person, size: 34) }
                VStack(alignment: .leading, spacing: 1) {
                    Text(person?.name ?? computer?.snapshot?.tabs[route.tab]?.label ?? "Terminal")
                        .font(Theme.Text.lg.weight(.semibold)).foregroundStyle(Theme.ink).lineLimit(1)
                    HStack(spacing: 5) {
                        StatusDot(tone: computer?.online == true ? .ok : .off)
                        Text([person?.title, computer?.name].compactMap { $0 }.joined(separator: " / ")).font(Theme.Text.micro).foregroundStyle(Theme.muted)
                    }
                }
                Spacer(minLength: 0)
                if managed && ready {
                    Menu {
                        if person?.main == false {
                            Button("Identity & scope") { edit = true }
                        }
                        if let runs = chat?.runs {
                            Section([runs.provider, runs.model, runs.effort].compactMap { $0 }.joined(separator: " / ")) {
                                Menu("Account") {
                                    ForEach(computer?.snapshot?.accounts.filter { !$0.hidden } ?? []) { account in
                                        Button(account.name) { run { try await chat?.set(["account": account.id]) } }
                                    }
                                }
                                modelOptions(runs)
                                Menu("Permission mode") {
                                    ForEach(runs.modes, id: \.self) { mode in
                                        Button {
                                            run { try await chat?.set(["mode": mode]) }
                                        } label: {
                                            if mode == runs.mode { Label(mode.capitalized, systemImage: "checkmark") }
                                            else { Text(mode.capitalized) }
                                        }
                                    }
                                }
                            }
                        }
                        Button("Fresh chat", role: .destructive) { fresh = true }
                    } label: {
                        Image(systemName: "ellipsis").frame(width: 44, height: 44)
                    }.accessibilityLabel("Chat settings")
                }
            }
            .padding(.trailing, Theme.Space.s4)
            Hairline()
        }
        .background(Theme.chrome)
        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
    }

    @ViewBuilder private func modelOptions(_ runs: ChatRun) -> some View {
        let options = models.filter { $0.provider == runs.provider }
        if !options.isEmpty {
            Menu("Model") {
                ForEach(options) { model in
                    if let cli = model.cli {
                        Button(model.name) { run { try await chat?.set(["model": cli]) } }
                    }
                }
            }
        }
        if let model = options.first(where: { $0.cli == runs.model || $0.id == runs.model }),
            !model.efforts.isEmpty {
            Menu("Effort") {
                ForEach(model.efforts, id: \.self) { effort in
                    Button(effort.capitalized) { run { try await chat?.set(["effort": effort]) } }
                }
            }
        }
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
            if person != nil {
                Button { showKeys.toggle() } label: {
                    Image(systemName: "keyboard").frame(width: 44, height: 44)
                        .foregroundStyle(showKeys ? Theme.brand : Theme.muted)
                }.accessibilityLabel("Terminal keys")
            }
            TextField(person.map { "Message \($0.name)…" } ?? "Message", text: $draft, axis: .vertical)
                .focused($typing)
                .lineLimit(1...5)
                .font(Theme.Text.lg)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .padding(.vertical, 11)
                .accessibilityIdentifier("input")
            Button {
                guard let chat else { return }
                let text = draft
                let asChat = managed
                sending = true
                problem = nil
                Task {
                    defer { sending = false }
                    do {
                        try await chat.send(text, asChat: asChat)
                        if draft == text { draft = "" }
                    } catch { problem = error.localizedDescription }
                }
            } label: {
                Image(systemName: "arrow.up").font(.system(size: 16, weight: .bold))
                    .foregroundStyle(Theme.brandInk)
                    .frame(width: Theme.touch, height: Theme.touch)
                    .background(Theme.brand, in: RoundedRectangle(cornerRadius: Theme.Radius.sm))
            }
            .buttonStyle(.plain)
            .opacity(draft.isEmpty || !ready || sending ? 0.35 : 1)
            .disabled(draft.isEmpty || !ready || sending)
            .accessibilityLabel("Send")
        }
        .padding(.leading, person == nil ? 14 : 0).padding(5)
        .background(Theme.field, in: .rect(cornerRadius: 14))
        .overlay { RoundedRectangle(cornerRadius: 14).stroke(Theme.lineStrong) }
        .padding(.horizontal, 12).padding(.vertical, 8)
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
    let person: Companion?
    @State private var open = false

    var body: some View {
        switch item.role {
        case .user:
            Text(item.text).textSelection(.enabled).padding(12)
                .background(Theme.overlay, in: .rect(cornerRadius: 14))
                .frame(maxWidth: .infinity, alignment: .trailing).padding(.leading, 36)
        case .agent:
            if let person {
                HStack { Figure(person: person, size: 28); Text(person.name).bold().foregroundStyle(person.tint) }
            }
            ForEach(Array(ChatBlock.parse(item.text).enumerated()), id: \.offset) { _, block in
                switch block {
                case .text(let text): Text(text).font(Theme.Text.lg).textSelection(.enabled)
                case .code(let code), .table(let code): sideways(code)
                }
            }
        case .tool:
            VStack(alignment: .leading, spacing: 4) {
                Button {
                    open.toggle()
                } label: {
                    Label(item.text, systemImage: open ? "chevron.down" : "chevron.right")
                        .lineLimit(1).font(Theme.mono).foregroundStyle(Theme.muted).frame(minHeight: 44)
                }
                .disabled(item.detail == nil)
                if open, let detail = item.detail { sideways(detail) }
            }
        case .output:
            Text(item.text).font(Theme.mono).textSelection(.enabled)
        }
    }

    private func sideways(_ text: String) -> some View {
        ScrollView(.horizontal) {
            Text(text).font(Theme.Text.lg).textSelection(.enabled).fixedSize().padding(8)
        }
        .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.sm))
        .overlay(RoundedRectangle(cornerRadius: Theme.Radius.sm).stroke(Theme.line))
    }
}
