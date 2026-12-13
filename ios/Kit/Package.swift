// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "ShellrunnerKit",
    platforms: [.iOS(.v17), .macOS(.v14)],
    products: [.library(name: "ShellrunnerKit", targets: ["ShellrunnerKit"])],
    targets: [
        .target(name: "ShellrunnerKit"),
        .testTarget(name: "ShellrunnerKitTests", dependencies: ["ShellrunnerKit"]),
    ]
)
