// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Fabian Schmieder
import SwiftUI

extension Traffic {
  enum Panel: String, Identifiable {
    case diagnosis, groups, erase, daemon, preferences, share, options, guide
    var id: String { rawValue }
  }
  var local: Bool { !m.demo && !m.readOnly }
  var stored: Bool { (local && !m.session.hasPrefix("direct-")) || m.state == "archive" }
  var canWrite: Bool {
    m.demo
      || ((local || (m.session == "https" && m.remoteCommands)) && m.state == "connected"
        && !m.paused)
  }
  var canRetry: Bool { !m.demo && ["offline", "retrying"].contains(m.state) }
  var unavailable: Set<String> {
    var ids = Set<String>()
    if !canWrite { ids.formUnion(["write", "read"]) }
    if !local || m.state != "connected" { ids.insert("disconnect") }
    if !canRetry { ids.insert("reconnect") }
    if !stored { ids.formUnion(["import", "older", "reload", "erase"]) }
    if !local || !stored { ids.formUnion(["erase", "daemon"]) }
    if !stored { ids.formUnion(["sent", "history"]) }
    if m.selection == nil { ids.formUnion(["copy", "raw", "sender", "group"]) }
    if !wide { ids.formUnion(["table", "details"]) }
    if m.busy {
      ids.formUnion([
        "close", "disconnect", "reconnect", "read", "write", "erase", "daemon", "import", "older",
        "export",
      ])
    }
    if filtered.isEmpty {
      ids.insert("next")
      if !stored { ids.insert("export") }
    }
    return ids
  }
  var checked: Set<String> {
    var result = Set<String>()
    if m.paused { result.insert("pause") }
    if details { result.insert("details") }
    if m.sidebar { result.insert("sidebar") }
    if table { result.insert("table") }
    return result
  }
  func description(_ row: Telegram) -> String {
    [
      row.date.ISO8601Format(), row.source, row.destination, m.named(row.title), row.service,
      row.reading, row.rawCemi,
    ].joined(separator: "\t")
  }
  func tint(_ row: Telegram) -> Color {
    if !color { return .secondary }
    if row.direction.lowercased() == "sent" { return .orange }
    switch row.service.lowercased() {
    case "response": return .green
    case "read": return .purple
    default: return .accentColor
    }
  }
  func actionButton(_ id: String, _ title: LocalizedStringKey, _ symbol: String) -> some View {
    Button {
      act(id)
    } label: {
      Label(title, systemImage: symbol)
    }
    .help(title).disabled(unavailable.contains(id))
  }
  var pauseButton: some View {
    actionButton("pause", m.paused ? "Resume" : "Pause", m.paused ? "play" : "pause")
  }
  var more: some View {
    Menu {
      if canWrite {
        actionButton("read", "Read group value…", "tray.and.arrow.down")
        actionButton("write", "Write group value…", "square.and.pencil")
      }
      actionButton("groups", "Group addresses…", "list.bullet")
      if wide { actionButton("table", table ? "Activity" : "Table", "tablecells") }
      #if os(macOS)
        if stored {
          actionButton("import", "Import ETS addresses…", "square.and.arrow.down")
          actionButton("older", "Older history", "arrow.up.to.line")
          actionButton("reload", "Reload history", "arrow.clockwise")
        }
        if local {
          actionButton("daemon", "Daemon and REST API…", "server.rack")
          Button("Clear capture…", role: .destructive) { act("erase") }
        }
      #else
        Button("Settings…") { panel = .preferences }
        Button("Quick start") { panel = .guide }
      #endif
      Divider()
      actionButton("diagnose", "Connection diagnostics", "stethoscope")
      if canRetry { actionButton("reconnect", "Reconnect", "arrow.clockwise") }
      if local && m.state == "connected" { actionButton("disconnect", "Disconnect", "link") }
      #if os(macOS)
        actionButton("close", "Close monitor", "xmark.circle")
      #endif
    } label: {
      Label("Actions", systemImage: "ellipsis.circle")
    }.disabled(m.busy)
  }
  func act(_ id: String) {
    guard !unavailable.contains(id) else { return }
    switch id {
    case "pause":
      m.paused.toggle()
      m.frame = ""
    case "details": details.toggle()
    case "sidebar": m.sidebar.toggle()
    case "table": table.toggle()
    case "search":
      showSearch = true
      DispatchQueue.main.async { searchFocus = true }
    case "resetSearch":
      m.query = ""
      showSearch = false
      searchFocus = false
    case "next":
      let rows = Array(filtered.reversed())
      guard !rows.isEmpty else { return }
      let i = rows.firstIndex(where: { $0.id == m.selection?.id }) ?? -1
      m.selection = rows[(i + 1) % rows.count]
      scrollID = m.selection?.id
    case "read":
      m.address = m.selection?.destination ?? ""
      m.showRead = true
    case "write": m.prepare(m.selection)
    case "close": m.finish()
    case "copy": if let row = m.selection { copyText(description(row)) }
    case "raw": if let row = m.selection { copyText(row.rawCemi) }
    case "sender", "group":
      if let row = m.selection {
        m.query = id == "sender" ? row.source : row.destination
        showSearch = true
      }
    case "sent", "history":
      m.scope = id == "sent" ? "sent" : "search"
      m.query = ""
      showSearch = true
    case "groups":
      groupFilter = ""
      panel = .groups
    case "diagnose":
      report = [m.title, m.state, m.detail, m.error ?? ""].filter { !$0.isEmpty }.joined(
        separator: "\n")
      panel = .diagnosis
    case "disconnect": showDisconnect = true
    case "reconnect":
      m.paused = false
      m.frame = ""
      m.error = nil
      if m.session == "https" { m.generation += 1 } else { m.action("reconnect") }
    case "erase": askErase("all", nil)
    case "reload": reload()
    case "older":
      guard let first = (m.olderRows.first ?? m.rows.first)?.id else { return }
      m.perform {
        let page = try await m.call("older", ["before": String(first)]).rows ?? []
        if page.isEmpty {
          selectionNotice = String(localized: "No older telegrams.")
        } else {
          m.olderRows = page + m.olderRows
          scrollID = page.last?.id
        }
      }
    case "daemon":
      panel = .daemon
      refreshService()
    case "export": panel = .share
    #if os(macOS)
      case "import":
        let picker = NSOpenPanel()
        if picker.runModal() == .OK, let url = picker.url {
          importFile = url
          latin = false
          panel = .options
        }
    #endif
    default: break
    }
  }
  func reload() {
    m.generation += 1
    m.rows = []
    m.olderRows = []
    m.selection = nil
    m.query = ""
    m.scope = "poll"
    m.frame = ""
    m.hasProject = false
    m.paused = false
    m.gap = false
  }
  func askErase(_ which: String, _ row: Telegram?) {
    guard local else { return }
    let fields = [
      "range": which, "line": String(row?.id ?? 0), "through": String(m.rows.last?.id ?? 0),
    ]
    m.perform {
      let result = try await m.call("counts", fields)
      range = fields
      archive = true
      summary = String(result.events ?? 0) + " / " + String(result.losses ?? 0)
      panel = .erase
    }
  }
  func refreshService(_ operation: String = "status") {
    m.perform {
      if operation == "stop" {
        _ = try await m.call("daemon", ["action": "stop", "confirmed": "true"])
        running = false
        listening = false
        panel = nil
        m.finish()
        return
      }
      if operation != "status" {
        var fields = ["action": operation, "endpoint": m.endpoint, "bind": bind]
        if !tokenEnv.isEmpty { fields["token_env"] = tokenEnv }
        _ = try await m.call("rest", fields)
      }
      let daemon = try await m.call("daemon", ["action": "status"])
      running = daemon.running ?? false
      summary = (daemon.samples ?? []).joined(separator: "\n")
      let rest = try await m.call("rest", ["action": "status"])
      listening = rest.enabled ?? false
      bind = rest.bind ?? bind
    }
  }
  var project: [GroupObject] {
    // Imported project values are descriptions. Only demo groups contain raw readings.
    var items = m.groups.map { group in
      guard m.demo else { return group }
      return GroupObject(
        name: group.name, address: group.address,
        value: Telegram.displayValue(group.value, dpt: group.dpt), dpt: group.dpt)
    }
    var known = Set(items.map(\.address))
    for row in m.rows.reversed() where known.insert(row.destination).inserted {
      items.append(
        GroupObject(
          name: row.title, address: row.destination, value: row.reading,
          dpt: row.enrichment.dpts.joined(separator: ", ")))
    }
    return items.filter {
      groupFilter.isEmpty
        || [$0.address, m.named($0.name), $0.dpt, $0.value].joined(separator: " ")
          .localizedCaseInsensitiveContains(groupFilter)
    }
  }
  #if os(iOS)
    private var exportPanel: some View {
      VStack(alignment: .leading, spacing: 16) {
        HStack(alignment: .firstTextBaseline) {
          Text("Export telegrams…").font(.title2.bold()).accessibilityAddTraits(.isHeader)
          Spacer()
          Button("Done") { panel = nil }.disabled(m.busy).fontWeight(.semibold)
        }
        exportActions
        ShareLink(item: filtered.map(description).joined(separator: "\n")) {
          Label("Share…", systemImage: "square.and.arrow.up").frame(maxWidth: .infinity)
        }.buttonStyle(.borderedProminent).controlSize(.large).disabled(filtered.isEmpty)
        if m.busy { ProgressView() }
        if let message = m.error { Notice(reason: message) }
      }.padding(24)
    }
  #endif

  @ViewBuilder private var exportActions: some View {
    #if os(macOS)
      Text("Export telegrams…").font(.title2.bold())
    #endif
    HStack {
      Text("Telegrams")
      Spacer()
      Text(filtered.count, format: .number).monospacedDigit()
    }.accessibilityElement(children: .combine)
    Text("Check the selection for sensitive data before sharing.")
      .font(.callout).foregroundStyle(.secondary)
    Button {
      copyText(filtered.map(description).joined(separator: "\n"))
      panel = nil
    } label: {
      Label("Copy visible telegrams", systemImage: "doc.on.doc")
    }.disabled(filtered.isEmpty)
  }

  @ViewBuilder func toolPanel(_ item: Panel) -> some View {
    switch item {
    #if os(iOS)
      case .share:
        ViewThatFits(in: .vertical) {
          exportPanel.fixedSize(horizontal: false, vertical: true)
          ScrollView { exportPanel }
        }
        .presentationSizing(.form.fitted(horizontal: false, vertical: true))
        .interactiveDismissDisabled(m.busy)
    #endif
    case .preferences: MonitorPreferences()
    case .guide: Guide()
    default:
      VStack(alignment: .leading, spacing: 15) {
        HStack {
          Spacer()
          Button("Done") { panel = nil }.disabled(m.busy)
        }
        switch item {
        case .diagnosis:
          Text("Connection diagnostics").font(.title2.bold())
          Status(state: m.state)
          if m.gap { Text("Some telegrams may be missing.") }
          if canRetry {
            if m.session.hasPrefix("direct-") {
              Text("Check local network access, the gateway address and available tunnel slots.")
            } else {
              Text("Check the gateway, network and host. Reconnecting never repeats a write.")
            }
          }
          ScrollView {
            Text(report).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
          }.frame(maxHeight: 160)
          Button("Copy diagnostic report") { copyText(report) }
          if canRetry {
            Button("Reconnect") {
              panel = nil
              act("reconnect")
            }
          }
        case .groups:
          Text("Group addresses").font(.title2.bold())
          TextField("Filter groups", text: $groupFilter)
          List(project, id: \.address) { g in
            Button {
              m.scope = "poll"
              m.query = g.address
              panel = nil
            } label: {
              HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 4) {
                  Text(m.named(g.name.isEmpty ? g.address : g.name)).font(.headline)
                  Text(g.address + "  " + g.dpt).font(.caption).foregroundStyle(.secondary)
                }
                Spacer(minLength: 0)
                Text(g.value).monospacedDigit().multilineTextAlignment(.trailing)
                  .foregroundStyle(.primary)
              }.padding(.vertical, 4).contentShape(Rectangle())
            }.buttonStyle(.plain)
          }.frame(minHeight: 240)
        case .erase:
          Text("Delete recorded data?").font(.title2.bold())
          Text("Telegrams / loss reports")
          Text(summary).monospacedDigit()
          Toggle("Archive the capture first", isOn: $archive)
          Button("Delete permanently", role: .destructive) {
            let fields = range.merging(["archive": archive ? "true" : "false", "confirmed": "true"])
            { _, v in v }
            m.perform {
              let result = try await m.call("erase", fields)
              selectionNotice = result.archive ?? String(localized: "Capture updated.")
              panel = nil
              reload()
            }
          }.disabled(m.busy)
        case .daemon:
          Text("Daemon and REST API").font(.title2.bold())
          Text(listening ? "REST API enabled" : "REST API disabled")
          if listening {
            Text(bind)
            Button("Disable REST API") { refreshService("disable") }
          } else {
            TextField("Listen address", text: $bind)
            TextField("Token environment variable", text: $tokenEnv)
            Button("Enable REST API") { refreshService("enable") }
          }
          Divider()
          Button("Stop daemon…", role: .destructive) { showStop = true }.disabled(!running)
            .alert("Stop daemon?", isPresented: $showStop) {
              Button("Cancel", role: .cancel) {}
              Button("Stop daemon", role: .destructive) { refreshService("stop") }
            } message: {
              Text(summary)
            }
        case .options:
          Text("Import ETS addresses…").font(.title2.bold())
          if let file = importFile {
            Text(file.lastPathComponent)
            if file.pathExtension.lowercased() != "xml" { Toggle("Latin-1 encoding", isOn: $latin) }
            Button("Preview") {
              m.perform {
                let info = try await m.call(
                  "importPreview", ["path": file.path, "encoding": latin ? "latin1" : "utf8"])
                importPath = file.path
                preview = ([info.summary ?? ""] + (info.samples ?? [])).joined(separator: "\n")
                panel = nil
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.35) { showImport = true }
              }
            }
          }
        #if os(macOS)
          case .share:
            exportActions
            if stored {
              Button("Save full capture as CSV…") {
                let save = NSSavePanel()
                save.nameFieldStringValue = "devknx.csv"
                if save.runModal() == .OK, let url = save.url {
                  panel = nil
                  m.action("export", extra: ["path": url.path])
                }
              }
            }
        #endif
        default: EmptyView()
        }
        if m.busy { ProgressView().controlSize(.small) }
        if let message = m.error { Notice(reason: message) }
      }.formScreen().interactiveDismissDisabled(m.busy)
    }
  }
}
