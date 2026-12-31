import Foundation
// SPDX-License-Identifier: GPL-3.0-only
import SwiftUI

struct MonitorActions {
  var disabled: Set<String> = []
  var checked: Set<String> = []
  let run: (String) -> Void
}
private struct ActionKey: FocusedValueKey { typealias Value = MonitorActions }
private struct LauncherKey: FocusedValueKey { typealias Value = MonitorActions }
extension FocusedValues {
  var monitorActions: MonitorActions? {
    get { self[ActionKey.self] }
    set { self[ActionKey.self] = newValue }
  }
  var launcher: MonitorActions? {
    get { self[LauncherKey.self] }
    set { self[LauncherKey.self] = newValue }
  }
}
enum Recent {
  static var items: [String] {
    UserDefaults.standard.stringArray(forKey: "monitor.recent") ?? []
  }
  static func add(_ name: String) {
    guard !name.isEmpty else { return }
    UserDefaults.standard.set(
      [name] + Array(items.filter { $0 != name }.prefix(7)), forKey: "monitor.recent")
  }
}

struct MonitorCommands: Commands {
  @FocusedValue(\.monitorActions) var actions
  @FocusedValue(\.launcher) var launcher
  @AppStorage("monitor.fontSize") var fontSize = 13.0
  @AppStorage("monitor.autoFollow") var follow = true
  @AppStorage("monitor.colors") var colors = true
  func command(_ title: LocalizedStringKey, _ id: String, _ icon: String) -> some View {
    let target =
      ["open", "discover", "demo", "guide", "preferences", "connect"].contains(id)
      ? launcher : actions
    return Button {
      target?.run(id)
    } label: {
      Label(title, systemImage: target?.checked.contains(id) == true ? "checkmark" : icon)
    }.disabled(target == nil || target?.disabled.contains(id) == true)
  }
  var body: some Commands {
    CommandGroup(after: .newItem) {
      #if os(macOS)
        command("Open saved capture…", "open", "folder").keyboardShortcut("o")
        Menu("Open Recent") {
          ForEach(Recent.items, id: \.self) { path in
            Button(path) { launcher?.run("recent:" + path) }
          }
          Divider()
          Button("Clear Menu") { UserDefaults.standard.removeObject(forKey: "monitor.recent") }
        }.disabled(launcher?.disabled.contains("open") != false || Recent.items.isEmpty)
      #endif
      command("Export telegrams…", "export", "square.and.arrow.up").keyboardShortcut(
        "e", modifiers: [.command, .shift])
      command("Close monitor", "close", "xmark.circle")
    }
    CommandGroup(after: .textEditing) {
      command("Find…", "search", "magnifyingglass").keyboardShortcut("f")
      command("Find Next", "next", "chevron.down").keyboardShortcut("g")
      command("Clear filter", "resetSearch", "xmark.circle").keyboardShortcut(
        "f", modifiers: [.command, .shift])
    }
    CommandGroup(after: .toolbar) {
      command(actions?.checked.contains("pause") == true ? "Resume" : "Pause", "pause", "pause")
        .keyboardShortcut("p", modifiers: [.command, .shift])
      #if os(macOS)
        command("Toggle sidebar", "sidebar", "sidebar.left").keyboardShortcut(
          "s", modifiers: [.control, .command])
      #endif
      command("Details", "details", "sidebar.right").keyboardShortcut(
        "i", modifiers: [.option, .command])
      command("Table", "table", "tablecells")
      Toggle("Color by service", isOn: $colors)
      Toggle("Follow new messages", isOn: $follow)
      Divider()
      Button("Larger text") { fontSize = min(fontSize + 1, 26) }.keyboardShortcut("+")
      Button("Smaller text") { fontSize = max(fontSize - 1, 10) }.keyboardShortcut("-")
      Button("Actual size") { fontSize = 13 }.keyboardShortcut("0")
    }
    CommandMenu("Connection") {
      command("Find gateways", "discover", "antenna.radiowaves.left.and.right")
      command("Connect", "connect", "link")
      command("Reconnect", "reconnect", "arrow.clockwise").keyboardShortcut("k")
      command("Disconnect", "disconnect", "link.badge.minus")
      Divider()
      command("Connection diagnostics", "diagnose", "stethoscope")
      #if os(macOS)
        command("Daemon and REST API…", "daemon", "server.rack")
      #endif
    }
    CommandMenu("Telegram") {
      command("Read group value…", "read", "tray.and.arrow.down").keyboardShortcut(
        "r", modifiers: [.command, .shift])
      command("Write group value…", "write", "square.and.pencil")
      command("Copy telegram", "copy", "doc.on.doc").keyboardShortcut(
        "c", modifiers: [.command, .shift])
      command("Copy raw data", "raw", "number")
      Divider()
      command("Filter by address", "group", "line.3.horizontal.decrease.circle")
      command("Filter by sender", "sender", "person")
      #if os(macOS)
        command("Sent", "sent", "paperplane")
      #endif
    }
    #if os(macOS)
      CommandMenu("Project") {
        command("Import ETS addresses…", "import", "square.and.arrow.down").keyboardShortcut(
          "i", modifiers: [.command, .shift])
        command("Group addresses…", "groups", "list.bullet")
        command("History", "history", "clock")
        command("Older history", "older", "arrow.up.to.line")
        command("Reload history", "reload", "arrow.clockwise")
        command("Clear capture…", "erase", "trash")
      }
    #endif
    CommandGroup(after: .help) {
      command("Quick start", "guide", "book")
      command("Open demo", "demo", "play.circle")
      command("Diagnostic report…", "diagnose", "doc.text.magnifyingglass")
    }
    #if os(iOS)
      CommandGroup(replacing: .appSettings) {
        command("Settings…", "preferences", "gearshape").keyboardShortcut(",")
      }
    #endif
  }
}

struct MonitorPreferences: View {
  @AppStorage("monitor.fontSize") var fontSize = 13.0
  @AppStorage("monitor.autoFollow") var follow = true
  @AppStorage("monitor.colors") var colors = true
  @AppStorage("monitor.interval") var interval = 0.5
  @AppStorage("monitor.startDemo") var demo = false
  @Environment(\.dismiss) var dismiss
  var body: some View {
    #if os(macOS)
      TabView {
        general.tabItem { Label("General", systemImage: "gearshape") }
        display.tabItem { Label("Display", systemImage: "textformat.size") }
        connection.tabItem { Label("Connection", systemImage: "network") }
        advanced.tabItem { Label("Advanced", systemImage: "slider.horizontal.3") }
      }.padding().frame(width: 510, height: 260)
    #else
      NavigationStack {
        List {
          Section("General") { general }
          Section("Display") { display }
          Section("Connection") { connection }
          Section("Advanced") { advanced }
        }.navigationTitle("Settings").toolbar { Button("Done") { dismiss() } }
      }
    #endif
  }
  var general: some View { Toggle("Start in demo mode", isOn: $demo).padding() }
  var display: some View {
    VStack(alignment: .leading, spacing: 16) {
      Toggle("Follow new messages", isOn: $follow)
      Toggle("Color by service", isOn: $colors)
      HStack {
        Text("Text size")
        Slider(value: $fontSize, in: 10...26, step: 1)
        Text(Int(fontSize), format: .number).monospacedDigit()
      }
      Text("Sample message").font(.system(size: fontSize, design: .monospaced))
    }.padding()
  }
  var connection: some View {
    Picker("Refresh interval", selection: $interval) {
      Text("350 ms").tag(0.35)
      Text("500 ms").tag(0.5)
      Text("1 s").tag(1.0)
      Text("2 s").tag(2.0)
    }.padding()
  }
  var advanced: some View {
    VStack(spacing: 12) {
      #if os(macOS)
        Button("Forget recent items") {
          UserDefaults.standard.removeObject(forKey: "monitor.recent")
        }
      #endif
      Button("Restore display defaults") {
        fontSize = 13
        follow = true
        colors = true
        interval = 0.5
      }
    }.padding()
  }
}
struct Guide: View {
  @Environment(\.dismiss) var dismiss
  var body: some View {
    VStack(alignment: .leading, spacing: 16) {
      Text("Quick start").font(.title.bold())
      #if os(macOS)
        Label(
          "Find a gateway or open a saved capture. Select a telegram to inspect its value.",
          systemImage: "network")
      #else
        Label(
          "Enter your KNX gateway IP address to connect directly. Use Remote for a running devknx session.",
          systemImage: "network")
      #endif
      Label("A write always requires a preview and confirmation.", systemImage: "checkmark.shield")
      #if os(macOS)
        Label("Pause freezes the view. The connection stays open.", systemImage: "pause.circle")
      #else
        Label("Pause stops fetching telegrams. Resume to load the messages you missed.", systemImage: "pause.circle")
      #endif
      Label(
        "Use Connection diagnostics to check an interrupted session.", systemImage: "stethoscope")
      Button("Done") { dismiss() }.keyboardShortcut(.defaultAction)
    }.formScreen()
  }
}
