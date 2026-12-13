import SwiftUI

/// shellrunner's mark: the prompt chevron and the cursor, as on the app icon.
struct BrandMark: View {
    var size: CGFloat = 20

    var body: some View {
        Canvas { context, canvas in
            let unit = canvas.width / 16
            var chevron = Path()
            chevron.move(to: CGPoint(x: 3 * unit, y: 3.5 * unit))
            chevron.addLine(to: CGPoint(x: 7.5 * unit, y: 8 * unit))
            chevron.addLine(to: CGPoint(x: 3 * unit, y: 12.5 * unit))
            context.stroke(
                chevron, with: .color(Theme.ink),
                style: StrokeStyle(lineWidth: 2.2 * unit, lineCap: .round, lineJoin: .round))
            let cursor = CGRect(x: 8.5 * unit, y: 11.4 * unit, width: 6 * unit, height: 2.2 * unit)
            context.fill(Path(roundedRect: cursor, cornerRadius: 0.6 * unit), with: .color(Theme.brand))
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

/// The mark and the name in mono, the way the app presents itself.
struct Wordmark: View {
    var large = false

    var body: some View {
        HStack(spacing: large ? 10 : 7) {
            BrandMark(size: large ? 36 : 20)
            Text("shellrunner")
                .font(large ? .system(.title, design: .monospaced).weight(.semibold) : Theme.Text.title)
                .foregroundStyle(Theme.ink)
                .lineLimit(1).minimumScaleFactor(0.5)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("shellrunner")
    }
}
