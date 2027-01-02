import ShellrunnerKit
import SwiftUI

extension Companion {
    var tint: Color { Color(hex: UInt32(color.dropFirst(), radix: 16) ?? 0xe8c26a) }
}

struct Figure: View {
    let person: Companion
    var size: CGFloat = 38

    var body: some View {
        Image("\(person.shape)-body").resizable().renderingMode(.template)
            .foregroundStyle(person.tint)
            .overlay { Image("\(person.shape)-face").resizable().renderingMode(.original) }
            .frame(width: size, height: size)
            .accessibilityHidden(true)
    }
}

struct CompanionStrip: View {
    let computers: [Computer]
    var current: ChatRoute?
    let open: (ChatRoute) -> Void

    private struct Entry: Identifiable {
        let person: Companion
        let host: String
        let id: ChatRoute
    }

    private var entries: [Entry] {
        computers.filter(\.online).flatMap { host in
            (host.snapshot?.companions ?? []).compactMap { person -> Entry? in
                guard let tab = person.tab, host.snapshot?.tabs[tab] != nil else { return nil }
                return Entry(person: person, host: host.name, id: ChatRoute(computer: host.id, tab: tab))
            }
        }
    }

    var body: some View {
        let all = entries
        let mains = all.filter(\.person.main)
        if !all.isEmpty {
            HStack(spacing: 0) {
                if mains.count == 1, let main = mains.first {
                    tile(main).padding(.horizontal, 8)
                    Divider().frame(height: 52)
                }
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 6) {
                        if mains.count > 1 {
                            ForEach(mains) { tile($0) }
                            Divider().frame(height: 52)
                        }
                        ForEach(all.filter { !$0.person.main }) { tile($0) }
                    }
                    .padding(.horizontal, 8)
                }
            }
            .padding(.vertical, 7)
            .background(Theme.chrome)
            .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
            Hairline()
        }
    }

    private func tile(_ entry: Entry) -> some View {
        let person = entry.person
        let selected = entry.id == current
        return Button { open(entry.id) } label: {
            VStack(spacing: 2) {
                if person.main {
                    HStack(spacing: 4) {
                        Figure(person: person, size: 32)
                        Text(person.name).bold().lineLimit(1)
                    }
                    Text("Main companion").font(Theme.Text.micro.weight(.semibold))
                } else {
                    Figure(person: person, size: 34)
                    Text(person.name).lineLimit(1)
                }
                if computers.count > 1 { Text(entry.host).font(Theme.Text.micro).foregroundStyle(Theme.muted).lineLimit(1) }
            }
            .font(Theme.Text.xs)
            .foregroundStyle(person.main || selected ? person.tint : Theme.inkSecondary)
            .padding(.horizontal, 8).padding(.vertical, 5)
            .frame(minWidth: 62, maxWidth: person.main ? 148 : 112, minHeight: 62)
            .background(person.tint.opacity(selected ? 0.19 : person.main ? 0.09 : 0), in: .rect(cornerRadius: 12))
            .overlay { RoundedRectangle(cornerRadius: 12).stroke(selected ? person.tint : .clear) }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(selected)
        .accessibilityLabel([person.name, person.title, entry.host].joined(separator: ", "))
        .accessibilityIdentifier("companion-\(person.id)")
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

struct IdentityEditor: View {
    let computer: String
    @State var person: Companion
    @Environment(Phone.self) private var phone
    @Environment(\.dismiss) private var dismiss
    @State private var problem: String?
    @State private var saving = false
    private let colors = ["#e8c26a", "#7cb7ff", "#f29379", "#b89aff", "#66d9b3", "#e88db4"]
    private let names = ["Gold", "Blue", "Coral", "Purple", "Mint", "Pink"]

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 12) {
                    Figure(person: person, size: 80)
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 44))]) {
                        ForEach(["dome", "cuboid", "clover", "capsule", "droplet", "ears"], id: \.self) { shape in
                            let sample = preview(shape)
                            Button { person.shape = shape } label: {
                                Figure(person: sample, size: 44)
                                    .background(shape == person.shape ? Theme.selected : .clear, in: .rect(cornerRadius: 8))
                            }
                            .accessibilityLabel(shape)
                            .accessibilityAddTraits(shape == person.shape ? .isSelected : [])
                        }
                    }
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 44))]) {
                        ForEach(colors.indices, id: \.self) { index in
                            let selected = colors[index] == person.color
                            Button { person.color = colors[index] } label: {
                                Circle().fill(Color(hex: UInt32(colors[index].dropFirst(), radix: 16)!))
                                    .frame(width: 26, height: 26)
                                    .overlay { if selected { Image(systemName: "checkmark").foregroundStyle(Theme.canvas) } }
                                    .frame(width: 44, height: 44)
                            }
                            .accessibilityLabel(names[index])
                            .accessibilityAddTraits(selected ? .isSelected : [])
                        }
                    }
                    ShellField(placeholder: "Name", text: $person.name)
                    ShellField(placeholder: "Role", text: $person.role)
                    ShellField(placeholder: "Scope", text: $person.scope)
                    if let problem { Notice(text: problem) }
                    Button("Save") {
                        saving = true
                        Task {
                            do {
                                try await phone.update(computer, companion: person)
                                dismiss()
                            } catch { problem = error.localizedDescription }
                            saving = false
                        }
                    }
                    .buttonStyle(.shell(.primary))
                    .disabled(saving || person.name.trimmingCharacters(in: .whitespaces).isEmpty)
                }.padding()
            }
            .background(Theme.canvas)
            .navigationTitle(person.main ? "Main companion" : "Identity & scope")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { Button("Cancel") { dismiss() } }
        }
    }

    private func preview(_ shape: String) -> Companion {
        var copy = person
        copy.shape = shape
        return copy
    }
}
