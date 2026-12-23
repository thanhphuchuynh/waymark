// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "WaymarkKit",
    platforms: [.macOS(.v15), .iOS(.v18)],
    products: [.library(name: "WaymarkKit", targets: ["WaymarkKit"])],
    targets: [
        // Built by ../scripts/build-core.sh from crates/ffi.
        .binaryTarget(name: "WaymarkCoreFFI", path: "../build/WaymarkCore.xcframework"),
        .target(name: "WaymarkKit", dependencies: ["WaymarkCoreFFI"]),
        .testTarget(name: "WaymarkKitTests", dependencies: ["WaymarkKit"]),
    ]
)
