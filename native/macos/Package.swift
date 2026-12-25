// swift-tools-version: 6.4
import Foundation
import PackageDescription

let rustTarget = ProcessInfo.processInfo.environment["CARGO_TARGET_DIR"]
    ?? URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("target").path
let rustLibrary = ProcessInfo.processInfo.environment["IBIS_NATIVE_RUST_ARCHIVE"]
    ?? URL(fileURLWithPath: rustTarget).appendingPathComponent("debug/libibis_native_ffi.a").path

let package = Package(
    name: "IbisNative",
    platforms: [.macOS(.v27)],
    targets: [
        .systemLibrary(name: "CIbisNative"),
        .target(name: "IbisPickerAction"),
        .executableTarget(name: "IbisControls", dependencies: ["IbisPickerAction"]),
        .executableTarget(name: "IbisOCR", linkerSettings: [
            .linkedFramework("CoreGraphics"),
            .linkedFramework("ImageIO"),
            .linkedFramework("Vision"),
        ]),
        .executableTarget(
            name: "IbisNative",
            dependencies: ["CIbisNative", "IbisPickerAction"],
            linkerSettings: [
                .unsafeFlags([rustLibrary]),
                .linkedFramework("AppKit"),
                .linkedFramework("Carbon"),
                .linkedFramework("CoreGraphics"),
                .linkedFramework("CoreServices"),
                .linkedFramework("Security"),
                // The engine reads the system proxy (ibis-os proxy.rs).
                .linkedFramework("SystemConfiguration"),
            ]
        ),
        .testTarget(name: "IbisOCRTests", dependencies: ["IbisOCR"]),
        .testTarget(name: "IbisNativeTests", dependencies: ["IbisNative", "IbisPickerAction"]),
    ],
    swiftLanguageModes: [.v5]
)
