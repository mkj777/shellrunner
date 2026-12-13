import Foundation

/// A part of a message: wrapped text, or a block that scrolls sideways.
public enum ChatBlock: Equatable, Sendable {
    case text(String)
    case code(String)
    case table(String)

    public static func parse(_ message: String) -> [ChatBlock] {
        var blocks: [ChatBlock] = []
        var lines: [Substring] = []
        var fenced = false
        var table = false
        func flush() {
            let joined = lines.joined(separator: "\n")
            lines = []
            if fenced {
                blocks.append(.code(joined))
            } else if table {
                blocks.append(.table(joined))
            } else {
                let text = joined.trimmingCharacters(in: .whitespacesAndNewlines)
                if !text.isEmpty { blocks.append(.text(text)) }
            }
        }
        for line in message.split(separator: "\n", omittingEmptySubsequences: false) {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("```") {
                if fenced || !lines.isEmpty { flush() }
                fenced.toggle()
                table = false
                continue
            }
            let row = !fenced && trimmed.hasPrefix("|")
            if !fenced && row != table {
                if !lines.isEmpty { flush() }
                table = row
            }
            lines.append(line)
        }
        if !lines.isEmpty { flush() }
        return blocks
    }
}
