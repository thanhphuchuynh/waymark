// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "WaymarkKit",
    platforms: [.macOS(.v15), .iOS(.v18)],
    products: [.library(name: "WaymarkKit", targets: ["WaymarkKit"])],
    targets: [
        // Built by ../scripts/build-core.sh from crates/ffi.
        .binaryTarget(name: "WaymarkCoreFFI", path: "../build/WaymarkCore.xcframework"),
        // Render/ is built by ../scripts/build-render-js.sh from app/src.
        .target(name: "WaymarkKit", dependencies: ["WaymarkCoreFFI"], resources: [.copy("Render")]),
        // Fixtures are read by path (#filePath), not bundled.
        .testTarget(name: "WaymarkKitTests", dependencies: ["WaymarkKit"], exclude: ["Fixtures"]),
    ]
)
