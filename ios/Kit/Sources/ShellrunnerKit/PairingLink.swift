import Foundation

/// Where a computer listens and the code it shows.
public struct PairingLink: Equatable, Sendable {
    public static let port = 47615

    public var address: String
    public var code: String
    public var name: String

    public init?(url: String) {
        guard let parts = URLComponents(string: url), parts.scheme == "shellrunner", parts.host == "pair"
        else { return nil }
        let value = { (name: String) in parts.queryItems?.first { $0.name == name }?.value }
        guard let address = value("address"), let code = value("code") else { return nil }
        self.init(address: address, code: code)
        self.name = value("name") ?? ""
    }

    /// A typed code, with the Tailscale address or name of the computer that shows it.
    public init?(address: String, code: String) {
        var address = address.trimmingCharacters(in: .whitespacesAndNewlines)
        let digits = code.filter { !$0.isWhitespace }
        guard !address.isEmpty, !address.contains("/"), !address.contains(" "),
            digits.count == 6, digits.allSatisfy({ $0.isASCII && $0.isNumber })
        else { return nil }
        if !address.contains(":") { address += ":\(Self.port)" }
        self.address = address
        self.code = digits
        name = ""
    }
}
