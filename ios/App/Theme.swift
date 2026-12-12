import SwiftUI

/// The colours of `src/styles/tokens.css`.
enum Theme {
    static let canvas = Color(hex: 0x161719)
    static let chrome = Color(hex: 0x1b1d1f)
    static let field = Color(hex: 0x111214)
    static let line = Color(hex: 0x2a2d30)
    static let ink = Color(hex: 0xe8eaec)
    static let muted = Color(hex: 0x8b9096)
    static let brand = Color(hex: 0xc6f24e)
    static let brandInk = Color(hex: 0x161c05)
    static let faint = Color(hex: 0x666b71)
    static let track = Color(hex: 0x34373b)
    static let ok = Color(hex: 0x3ecf8e)
    static let warn = Color(hex: 0xf2a93b)
    static let danger = Color(hex: 0xf4665c)
    static let mono = Font.system(.footnote, design: .monospaced)
}

extension View {
    /// The canvas of the app behind a list or form.
    func graphite() -> some View {
        scrollContentBackground(.hidden).background(Theme.canvas)
    }
}

extension Color {
    init(hex: UInt32) {
        self.init(
            red: Double(hex >> 16 & 0xff) / 255, green: Double(hex >> 8 & 0xff) / 255,
            blue: Double(hex & 0xff) / 255)
    }
}
