import SwiftUI

/// The semantic layer of `src/styles/tokens.css`, and the few values only a phone needs.
enum Theme {
    static let canvas = Color(hex: 0x161719)
    static let chrome = Color(hex: 0x1b1d1f)
    static let overlay = Color(hex: 0x222427)
    static let field = Color(hex: 0x111214)
    static let hover = Color.white.opacity(0.05)
    static let selected = Color.white.opacity(0.09)
    static let track = Color(hex: 0x34373b)
    static let scrim = Color(hex: 0x111214).opacity(0.62)

    static let line = Color(hex: 0x2a2d30)
    static let lineStrong = Color(hex: 0x34373b)

    static let ink = Color(hex: 0xe8eaec)
    static let inkSecondary = Color(hex: 0xc4c8cc)
    static let muted = Color(hex: 0x8b9096)
    static let faint = Color(hex: 0x666b71)

    static let brand = Color(hex: 0xc6f24e)
    static let brandInk = Color(hex: 0x161c05)
    static let ok = Color(hex: 0x3ecf8e)
    static let warn = Color(hex: 0xf2a93b)
    static let danger = Color(hex: 0xf4665c)
    static let claude = Color(hex: 0xd97757)

    /// Radii as on the desktop.
    enum Radius {
        static let xs: CGFloat = 2
        static let sm: CGFloat = 4
        static let md: CGFloat = 6
    }

    /// A step of four points; rows and bars are built from these.
    enum Space {
        static let s1: CGFloat = 4
        static let s2: CGFloat = 8
        static let s3: CGFloat = 12
        static let s4: CGFloat = 16
        static let s5: CGFloat = 24
    }

    /// Smallest thing a finger can hit.
    static let touch: CGFloat = 44
    static let barHeight: CGFloat = 56
    static let hairline: CGFloat = 1

    /// The desktop's type scale, one step larger for a finger and scaled with Dynamic Type.
    enum Text {
        static let micro = Font.system(.caption2, design: .monospaced)
        static let xs = Font.system(.caption, design: .monospaced)
        static let sm = Font.system(.footnote)
        static let base = Font.system(.subheadline)
        static let lg = Font.system(.body)
        static let title = Font.system(.title3, design: .monospaced).weight(.semibold)
        static let mono = Font.system(.footnote, design: .monospaced)
        static let monoBase = Font.system(.subheadline, design: .monospaced)
    }

    static let mono = Text.mono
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
