import Foundation

/// What the QR code of a computer holds: where it listens and the code it shows.
public struct PairingLink: Equatable, Sendable {
    public var address: String
    public var code: String
    public var name: String

    public init?(url: String) {
        guard let parts = URLComponents(string: url), parts.scheme == "shellrunner", parts.host == "pair"
        else { return nil }
        let value = { (name: String) in parts.queryItems?.first { $0.name == name }?.value }
        guard let address = value("address"), !address.isEmpty, !address.contains("/"),
            let code = value("code"), code.count == 6, code.allSatisfy({ $0.isASCII && $0.isNumber })
        else { return nil }
        self.address = address
        self.code = code
        name = value("name") ?? ""
    }
}
