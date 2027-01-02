import SwiftUI

/// The iPhone counterparts of `src/ui`: every screen is built from these.

/// A line of one pixel.
struct Hairline: View {
    var strong = false

    var body: some View {
        Rectangle().fill(strong ? Theme.lineStrong : Theme.line).frame(height: Theme.hairline)
            .accessibilityHidden(true)
    }
}

struct SectionLabel: View {
    var text: String
    var trailing: String?

    init(_ text: String, trailing: String? = nil) {
        self.text = text
        self.trailing = trailing
    }

    var body: some View {
        HStack {
            Text(text).font(.subheadline.weight(.semibold))
            Spacer()
            if let trailing { Text(trailing).textCase(nil).tracking(0) }
        }
        .font(Theme.Text.micro)
        .foregroundStyle(Theme.muted)
        .padding(.horizontal, Theme.Space.s4)
        .padding(.top, Theme.Space.s5)
        .padding(.bottom, Theme.Space.s2)
        .accessibilityAddTraits(.isHeader)
    }
}

/// The state of a computer or a terminal in one dot.
struct StatusDot: View {
    enum Tone { case ok, off, unread, busy, warn }
    var tone: Tone
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var dim = false

    private var color: Color {
        switch tone {
        case .ok: Theme.ok
        case .off: Theme.faint
        case .unread: Theme.brand
        case .busy: Color(hex: 0x7ab8ff)
        case .warn: Theme.warn
        }
    }

    var body: some View {
        Circle().fill(color).frame(width: 7, height: 7)
            .opacity(tone == .busy && !reduceMotion && dim ? 0.35 : 1)
            .animation(tone == .busy && !reduceMotion ? .easeInOut(duration: 0.9).repeatForever() : nil, value: dim)
            .onAppear { dim = true }
            .accessibilityHidden(true)
    }
}

/// A 2-pixel lime bar marks the selected row, never a filled colour.
struct CursorBar: ViewModifier {
    var on: Bool

    func body(content: Content) -> some View {
        content
            .background(on ? Theme.selected : .clear)
            .overlay(alignment: .leading) {
                if on { Rectangle().fill(Theme.brand).frame(width: 2).padding(.vertical, 6) }
            }
    }
}

extension View {
    func cursorBar(_ on: Bool) -> some View { modifier(CursorBar(on: on)) }

    /// A list row that spans the whole width with a line below it.
    func rowStyle() -> some View {
        listRowInsets(EdgeInsets())
            .listRowBackground(Theme.canvas)
            .listRowSeparator(.hidden)
    }
}

/// A button: one `primary` per view, `secondary` outlined, `quiet` plain.
struct ShellButtonStyle: ButtonStyle {
    enum Kind { case primary, secondary, quiet, danger }
    var kind: Kind = .secondary
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(Theme.Text.base.weight(kind == .primary ? .semibold : .regular))
            .foregroundStyle(foreground)
            .padding(.horizontal, Theme.Space.s4)
            .frame(minHeight: Theme.touch)
            .background(background(configuration.isPressed), in: RoundedRectangle(cornerRadius: Theme.Radius.sm))
            .overlay {
                if kind == .secondary || kind == .danger {
                    RoundedRectangle(cornerRadius: Theme.Radius.sm).stroke(Theme.lineStrong)
                }
            }
            .opacity(enabled ? 1 : 0.45)
            .contentShape(Rectangle())
    }

    private var foreground: Color {
        switch kind {
        case .primary: Theme.brandInk
        case .danger: Theme.danger
        case .quiet: Theme.muted
        case .secondary: Theme.ink
        }
    }

    private func background(_ pressed: Bool) -> Color {
        switch kind {
        case .primary: pressed ? Theme.brand.opacity(0.8) : Theme.brand
        default: pressed ? Theme.selected : .clear
        }
    }
}

extension ButtonStyle where Self == ShellButtonStyle {
    static var shell: ShellButtonStyle { ShellButtonStyle() }
    static func shell(_ kind: ShellButtonStyle.Kind) -> ShellButtonStyle { ShellButtonStyle(kind: kind) }
}

/// A key the terminal knows and the phone has not: small, mono, outlined.
struct KeyCap: View {
    var label: String
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(label)
                .font(Theme.Text.xs)
                .foregroundStyle(Theme.ink)
                .padding(.horizontal, Theme.Space.s3)
                .frame(minWidth: Theme.touch, minHeight: Theme.touch - 8)
                .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.xs))
                .overlay(RoundedRectangle(cornerRadius: Theme.Radius.xs).stroke(Theme.lineStrong))
                .frame(minHeight: Theme.touch)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}

/// A text field as on the desktop: dark well, thin line, lime when focused.
struct ShellField: View {
    var placeholder: String
    @Binding var text: String
    var id = ""
    @FocusState private var focused: Bool

    var body: some View {
        TextField(placeholder, text: $text)
            .font(Theme.Text.monoBase)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .focused($focused)
            .accessibilityIdentifier(id)
            .padding(.horizontal, Theme.Space.s3)
            .frame(minHeight: Theme.touch)
            .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.sm))
            .overlay(
                RoundedRectangle(cornerRadius: Theme.Radius.sm).stroke(focused ? Theme.brand : Theme.lineStrong))
    }
}

/// A notice that stands between lines, in the colour of what it says.
struct Notice: View {
    var text: String
    var tone: Color = Theme.warn

    var body: some View {
        Text(text).font(Theme.Text.sm).foregroundStyle(Theme.ink)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.leading, Theme.Space.s3)
            .overlay(alignment: .leading) { Rectangle().fill(tone).frame(width: 2) }
        .padding(.horizontal, Theme.Space.s4)
        .padding(.vertical, Theme.Space.s3)
    }
}
