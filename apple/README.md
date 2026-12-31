# Apple UI

Build the macOS binary from the repository root with Xcode selected.

```sh
cargo build --locked --no-default-features --features full
target/debug/devknx gui
```

Cargo runs `apple/compile.sh` for macOS GUI builds. The app packaging script
compiles both string catalogs and the Icon Composer document into bundle
resources. Run the packaged app to test localization. A bare Cargo executable
has no bundled translations.

Generate the mobile project with XcodeGen after installing the Rust targets
on an Apple silicon Mac.

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
xcodegen generate --spec ios/project.yml
open ios/devknx.xcodeproj
```

Choose the app scheme and one simulator. Set the scheme launch argument
`--demo` for a hardware-free session. Configure the signing team for devices.
The Xcode build phase compiles the iOS Rust static library before linking.

## Interface

The shared SwiftUI code in this directory calls the Rust bridge off the main
actor. Requests are JSON objects with string fields. The bridge returns owned
UTF-8 JSON. Swift copies each result and calls `monitor_free` exactly once.
Session IDs are process-local. Only explicit user actions send commands.

The macOS implementation is in `src/apple.rs`. The iOS library shares the
Rust capture service, reconnect logic, bus operations, demo, DPT and cEMI
code. Direct tunnels run inside the app and require no daemon. The HTTPS client in `ios/App` uses
URLSession and keeps access tokens in memory.

## Localizations

Edit `Localizable.xcstrings` and the mobile `InfoPlist.xcstrings` in Xcode. The macOS privacy text lives in `resources/InfoPlist.xcstrings`. English is
the source language. German, French, Italian and Spanish started as DeepL
translations with manual terminology corrections. Keep protocol identifiers,
device data, addresses, tokens and command output out of translation inputs.
Service diagnostics from Rust can be shown verbatim.
