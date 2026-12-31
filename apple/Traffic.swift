// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Fabian Schmieder
import SwiftUI

struct Sidebar: View {
  @EnvironmentObject var m: Monitor
  var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: 14) {
        Text("Monitor").font(.caption.bold()).foregroundStyle(.secondary)
        Button {
          m.scope = "poll"
          m.query = ""
        } label: {
          Label("Traffic", systemImage: "waveform.path.ecg")
        }
        if !m.demo {
          Button {
            m.scope = "search"
          } label: {
            Label("History", systemImage: "clock")
          }
          Button {
            m.scope = "sent"
          } label: {
            Label("Sent", systemImage: "paperplane")
          }
        }
        if !m.groups.isEmpty {
          Divider()
          Text("Group addresses").font(.caption.bold()).foregroundStyle(.secondary)
        }
        ForEach(m.groups, id: \.address) { group in
          Button {
            m.scope = "poll"
            m.query = group.address
          } label: {
            VStack(alignment: .leading) {
              Text(m.named(group.name.isEmpty ? group.address : group.name))
              Text(group.address).font(.caption).foregroundStyle(.secondary)
            }
          }
        }
      }.frame(maxWidth: .infinity, alignment: .leading).padding(14)
    }.buttonStyle(.plain)
      .safeAreaInset(edge: .bottom) {
        Button {
          m.finish()
        } label: {
          Label("Close monitor", systemImage: "xmark.circle")
        }
        .buttonStyle(.borderless).padding().disabled(m.busy)
      }
  }
}

struct Traffic: View {
  @EnvironmentObject var m: Monitor
  @State var details = true
  @State var panel: Panel?
  @State var range: Fields = [:]
  @State var report = ""
  @State var groupFilter = ""
  @State var archive = true
  @State var bind = "127.0.0.1:8765"
  @State var tokenEnv = ""
  @State var running = false
  @State var listening = false
  @State var summary = ""
  @State var showStop = false
  @State var showDisconnect = false
  @State var showSearch = false
  @State var scrollID: Int64?
  @State var importFile: URL?
  @State var latin = false
  @State var selectionNotice = ""
  @FocusState var searchFocus: Bool
  @AppStorage("monitor.table") var table = false
  @AppStorage("monitor.colors") var color = true
  @AppStorage("monitor.autoFollow") var follow = true
  @AppStorage("monitor.fontSize") var fontSize = 13.0
  @State var importPath = ""
  @State var preview = ""
  @State var showImport = false
  #if os(iOS)
    @Environment(\.horizontalSizeClass) var size
    var wide: Bool { size == .regular }
  #else
    var wide: Bool { true }
  #endif
  var filtered: [Telegram] {
    if m.scope != "poll" { return m.matches }
    let rows = m.olderRows + m.rows
    if m.query.isEmpty { return rows }
    return rows.filter {
      $0.searchable.localizedCaseInsensitiveContains(m.query)
        || m.named($0.title).localizedCaseInsensitiveContains(m.query)
    }
  }
  var body: some View {
    VStack(spacing: 0) {
      HStack {
        Status(state: m.state)
        if m.paused { Image(systemName: "pause.fill").accessibilityLabel("Paused") }
        if canRetry { Button("Reconnect") { act("reconnect") }.disabled(m.busy) }
        if canRetry || m.error != nil {
          Button {
            act("diagnose")
          } label: {
            Label("Connection diagnostics", systemImage: "stethoscope").labelStyle(.iconOnly)
          }
        }
        Spacer()
        Text(m.scope == "sent" ? "Sent" : m.scope == "search" ? "History" : "Telegrams")
          .foregroundStyle(.secondary)
        Text(filtered.count, format: .number).monospacedDigit()
      }.padding()
      if showSearch || !m.query.isEmpty {
        HStack {
          Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
          TextField("Find a telegram", text: $m.query).textFieldStyle(.plain).focused($searchFocus)
            .onSubmit { act("next") }
          Button {
            act("resetSearch")
          } label: {
            Label("Clear filter", systemImage: "xmark.circle.fill").labelStyle(.iconOnly)
          }
        }.padding(10).background(.regularMaterial, in: RoundedRectangle(cornerRadius: 12)).padding(
          .horizontal
        ).padding(.bottom, 8)
      }
      if !selectionNotice.isEmpty {
        HStack {
          Text(selectionNotice).textSelection(.enabled)
          Spacer()
          Button("Done") { selectionNotice = "" }
        }.padding(.horizontal)
      }
      if !m.detail.isEmpty || m.error != nil {
        Notice(reason: m.error ?? m.detail).padding(.horizontal)
      }
      if m.gap {
        Label("Some telegrams may be missing.", systemImage: "clock.badge.exclamationmark").font(
          .callout
        ).padding(6)
      }
      Divider()
      #if os(iOS)
        if wide {
          GeometryReader { proxy in tabletMonitor(proxy.size) }
        } else {
          feed
        }
      #else
        splitMonitor
      #endif
    }
    .navigationTitle(m.session.hasPrefix("direct-") ? URL(string: m.endpoint)?.host ?? m.title : m.title)
    .monitorChange(of: m.rows.last?.id) { _ in
      if wide && m.selection == nil { m.selection = m.rows.last }
    }
    #if os(iOS)
      .navigationBarTitleDisplayMode(.inline)
    #endif
    .focusedSceneValue(
      \.monitorActions, MonitorActions(disabled: unavailable, checked: checked, run: act)
    )
    .sheet(item: $panel) { item in toolPanel(item) }
    .alert("Disconnect?", isPresented: $showDisconnect) {
      Button("Cancel", role: .cancel) {}
      Button("Disconnect", role: .destructive) {
        m.paused = false
        m.action("disconnect")
      }
    } message: {
      if m.session.hasPrefix("direct-") { Text("Stop the KNX connection on this device?") }
      else { Text("This stops the connection for everyone using this session.") }
    }
    .monitorChange(of: m.scope) { _ in
      m.selection = nil
      if m.scope != "poll" { showSearch = true }
    }
    .task(id: m.scope + ":" + m.query) {
      guard m.scope != "poll" else { return }
      m.matches = []
      do {
        try await Task.sleep(nanoseconds: 250_000_000)
        let result = try await m.call(m.scope, ["query": m.query])
        try Task.checkCancellation()
        m.matches = Array((result.rows ?? []).reversed())
      } catch { if !Task.isCancelled { m.error = error.localizedDescription } }
    }
    #if os(macOS)
      .toolbar(id: "devknx.traffic") {
        ToolbarItem(id: "pause") { pauseButton }
        ToolbarItem(id: "read") {
          if !m.readOnly { actionButton("read", "Read group value…", "tray.and.arrow.down") }
        }
        ToolbarItem(id: "write") {
          if !m.readOnly { actionButton("write", "Write group value…", "square.and.pencil") }
        }
        ToolbarItem(id: "details") { actionButton("details", "Details", "sidebar.right") }
        ToolbarItem(id: "export") { actionButton("export", "Export…", "square.and.arrow.up") }
        ToolbarItem(id: "search") { actionButton("search", "Find…", "magnifyingglass") }
        ToolbarItem(id: "more") { more }
      }
    #else
      .toolbar(id: "devknx.traffic") {
        ToolbarItem(id: "pause", placement: .topBarTrailing) { pauseButton }
        ToolbarItem(id: "details", placement: .topBarTrailing) {
          if wide { actionButton("details", "Details", "sidebar.right") }
        }
        ToolbarItem(id: "share", placement: .topBarTrailing) {
          actionButton("export", "Share…", "square.and.arrow.up")
        }
        ToolbarItem(id: "search", placement: .topBarTrailing) {
          if wide { actionButton("search", "Find…", "magnifyingglass") }
        }
        ToolbarItem(id: "more", placement: .topBarTrailing) { more }
        ToolbarItem(id: "filter", placement: .bottomBar) {
          if !wide && !showSearch && m.query.isEmpty {
            Button {
              act("search")
            } label: {
              Label("Find a telegram", systemImage: "magnifyingglass").labelStyle(.titleAndIcon)
            }
          }
        }
      }
    #endif
    .alert("Import ETS addresses?", isPresented: $showImport) {
      Button("Cancel", role: .cancel) {}
      Button("Import") {
        m.perform {
          _ = try await m.call("import", ["path": importPath])
          reload()
        }
      }
    } message: {
      Text(preview)
    }
    .sheet(isPresented: $m.sheet) { inspector }
    .sheet(isPresented: $m.showWrite) { CommandForm(write: true) }
    .sheet(isPresented: $m.showRead) { CommandForm(write: false) }
  }

  private var splitMonitor: some View {
    HStack(spacing: 0) {
      feed
      if wide && details {
        Divider()
        inspector.frame(minWidth: 195, idealWidth: 260, maxWidth: 310)
      }
    }
  }

  #if os(iOS)
    @AppStorage("monitor.groupOverview") private var showOverview = true

    private var recentGroups: [Telegram] {
      var seen = Set<String>()
      var result: [Telegram] = []
      for row in m.rows.reversed() where row.enrichment.value != nil {
        if seen.insert(row.destination).inserted { result.append(row) }
        if result.count == 6 { break }
      }
      return result.sorted { $0.destination.localizedStandardCompare($1.destination) == .orderedAscending }
    }

    private func tabletMonitor(_ size: CGSize) -> some View {
      let portrait = size.height > size.width
      let columns = portrait ? 2 : 3
      let groups = recentGroups
      let rows = (groups.count + columns - 1) / columns
      return VStack(spacing: 0) {
        splitMonitor
        if size.height >= 610 && m.scope == "poll" && m.query.isEmpty && !groups.isEmpty {
          Divider()
          VStack(spacing: 12) {
            HStack {
              Button { showOverview.toggle() } label: {
                Label("Group addresses", systemImage: showOverview ? "chevron.down" : "chevron.right")
                  .font(.headline).foregroundStyle(.primary)
              }.buttonStyle(.plain)
              Spacer()
              Button { act("groups") } label: {
                Label("Group addresses…", systemImage: "list.bullet").labelStyle(.iconOnly)
                  .frame(minWidth: 44, minHeight: 44)
              }.accessibilityIdentifier("all-groups")
            }
            if showOverview {
              ScrollView {
                LazyVGrid(
                  columns: Array(repeating: GridItem(.flexible(), spacing: 12), count: columns),
                  spacing: 12
                ) {
                  ForEach(groups, id: \.destination) { row in
                    groupButton(row)
                  }
                }
              }
              .frame(maxHeight: min(size.height * 0.34, CGFloat(rows) * 132))
            }
          }
          .padding(.horizontal, 18).padding(.bottom, showOverview ? 16 : 0)
          .background(Color(uiColor: .systemGroupedBackground))
        }
      }
    }

    private func groupButton(_ row: Telegram) -> some View {
      Button {
        m.selection = row
        details = true
        scrollID = row.id
      } label: {
        VStack(alignment: .leading, spacing: 8) {
          HStack {
            Image(systemName: row.symbol).foregroundStyle(tint(row))
            Text(m.named(row.title)).font(.headline).lineLimit(2)
          }
          Text(row.reading).font(.title2.bold()).monospacedDigit().lineLimit(2)
          HStack {
            Text(row.destination)
            Spacer()
            Text(row.date, style: .time)
          }.font(.caption).foregroundStyle(.secondary).monospacedDigit()
        }
        .padding(14).frame(maxWidth: .infinity, alignment: .leading)
        .background(Color(uiColor: .secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 16))
        .overlay {
          if details && m.selection?.id == row.id {
            RoundedRectangle(cornerRadius: 16).strokeBorder(Color.accentColor, lineWidth: 2)
          }
        }
      }.buttonStyle(.plain).accessibilityIdentifier("group-" + row.destination)
    }
  #endif

  var feed: some View {
    let items = filtered
    return ScrollViewReader { reader in
      List {
        ForEach(items.reversed()) { row in
          Button {
            m.selection = row
            m.sheet = !wide
            if wide { details = true }
          } label: {
            if table && wide {
              HStack(spacing: 10) {
                Text(row.date, style: .time).frame(width: 72, alignment: .leading)
                Text(row.source).frame(width: 55, alignment: .leading)
                Text(row.destination).frame(minWidth: 55, alignment: .leading)
                Text(row.serviceName).foregroundStyle(tint(row))
                Spacer()
                Text(row.reading)
              }.font(.system(size: fontSize, design: .monospaced)).padding(.vertical, 4)
                .contentShape(Rectangle())
            } else {
              HStack(spacing: 10) {
                Image(systemName: row.symbol).foregroundStyle(tint(row))
                  .frame(width: 32, height: 32).background(
                    tint(row).opacity(0.10), in: Circle())
                VStack(alignment: .leading, spacing: 4) {
                  Text(m.named(row.title)).font(.system(size: fontSize + 1, weight: .semibold))
                    .lineLimit(1).minimumScaleFactor(0.82).help(m.named(row.title))
                  Text(row.source + " → " + row.destination).font(.caption).foregroundStyle(
                    .secondary)
                }
                Spacer(minLength: 0)
                VStack(alignment: .trailing, spacing: 4) {
                  Text(row.reading).font(.system(size: fontSize + 1, weight: .medium))
                  Text(row.date, style: .time).font(.caption).foregroundStyle(.secondary)
                }.monospacedDigit()
              }.padding(.vertical, 5).contentShape(Rectangle())
            }
          }.buttonStyle(.plain).id(row.id).contextMenu {
            Button("Copy telegram") { copyText(description(row)) }
            Button("Copy raw data") { copyText(row.rawCemi) }
            Button("Filter by address") {
              m.selection = row
              act("group")
            }
            Button("Filter by sender") {
              m.selection = row
              act("sender")
            }
            if canWrite {
              Button("Read group value…") {
                m.selection = row
                act("read")
              }
              Button("Write group value…") {
                m.selection = row
                act("write")
              }
            }
            if local && stored {
              Divider()
              Button("Delete older telegrams…", role: .destructive) { askErase("older", row) }
              Button("Delete newer telegrams…", role: .destructive) { askErase("newer", row) }
            }
          }.listRowBackground(
            m.selection?.id == row.id && wide ? Color.accentColor.opacity(0.13) : Color.clear)
        }
      }.listStyle(.plain)
        .monitorChange(of: scrollID) { id in
          if let id {
            reader.scrollTo(id, anchor: .center)
            scrollID = nil
          }
        }
        .monitorChange(of: m.rows.last?.id) { id in
          if let id, follow, m.scope == "poll", m.query.isEmpty {
            reader.scrollTo(id, anchor: .top)
          }
        }
        .overlay {
          if items.isEmpty {
            Blank(
              icon: "waveform.path.ecg",
              title: m.query.isEmpty ? "Waiting for telegrams" : "No matching telegrams")
          }
        }
    }

  }
  @ViewBuilder var inspector: some View {
    if let row = m.selection {
      ScrollView {
        VStack(alignment: .leading, spacing: 14) {
          Text(m.named(row.title)).font(.title2.bold())
          Text(row.reading).font(.title.bold()).foregroundStyle(Color.accentColor)
          Divider()
          field("Time", row.date.formatted(date: .abbreviated, time: .standard))
          field("Source", row.source)
          field("Destination", row.destination)
          field("Service", row.serviceName)
          if !row.enrichment.dpts.isEmpty { field("Data type", row.enrichment.dpts.joined(separator: ", ")) }
          field("Raw telegram", row.rawCemi)
          Button("Copy telegram") { copyText(description(row)) }
          Button("Copy raw data") { copyText(row.rawCemi) }
          if canWrite && wide {
            Button("Read group value…") { act("read") }
            Button("Write group value…") { m.prepare(row) }
          }
          if !wide { Button("Done") { m.sheet = false } }
        }.frame(maxWidth: .infinity, alignment: .leading).padding(20)
      }
    } else {
      Blank(icon: "sidebar.right", title: "Select a telegram for details")
    }
  }
  func field(_ title: LocalizedStringKey, _ value: String) -> some View {
    VStack(alignment: .leading, spacing: 3) {
      Text(title).font(.caption).foregroundStyle(.secondary)
      Text(value).textSelection(.enabled).monospacedDigit()
    }
  }
}

struct CommandForm: View {
  let write: Bool
  @EnvironmentObject var m: Monitor
  @Environment(\.dismiss) var dismiss
  var body: some View {
    VStack(alignment: .leading, spacing: 14) {
      Text(write ? "Write group value" : "Read group value").font(.title2.bold())
      if m.demo {
        Picker("Group address", selection: $m.address) {
          Text("Choose a device").tag("")
          ForEach(m.groups, id: \.address) { item in Text(m.named(item.name)).tag(item.address) }
        }.monitorChange(of: m.address) { address in
          if let item = m.groups.first(where: { $0.address == address }) {
            m.dpt = item.dpt
            m.value = item.value
          }
        }
      } else {
        TextField("Group address", text: $m.address).hostField()
      }
      if write {
        if !m.demo { TextField("Data type", text: $m.dpt).hostField() }
        if m.dpt == "DPT-1-1" {
          Picker("Value", selection: $m.value) {
            Text("Off").tag("false")
            Text("On").tag("true")
          }.pickerStyle(.segmented)
        } else {
          TextField("Value", text: $m.value)
        }
        if !m.frame.isEmpty {
          Text("Check the telegram before sending.").font(.headline)
          Text(m.frame).font(.body.monospaced()).textSelection(.enabled)
        }
      }
      if let error = m.error { Notice(reason: error) }
      HStack {
        Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
        Spacer()
        Button(write ? (m.frame.isEmpty ? "Preview" : "Confirm write") : "Read") {
          let fields = ["address": m.address, "value": m.value, "dpt": m.dpt, "frame": m.frame]
          m.perform {
            #if os(iOS)
              if m.session == "https" {
                guard let client = m.client, m.remoteCommands, m.state == "connected", !m.paused
                else { throw URLError(.notConnectedToInternet) }
                let operation = write ? (m.frame.isEmpty ? "preview" : "write") : "read"
                m.frame = ""
                let result = try await client.operate(
                  operation, endpoint: m.endpoint, fields: fields)
                if operation == "preview" { m.frame = result } else { dismiss() }
                return
              }
            #endif
            if write && m.frame.isEmpty {
              m.frame = try await m.call("preview", fields).frame ?? ""
            } else {
              _ = try await m.call(write ? "write" : "read", fields)
              dismiss()
            }
          }
        }.buttonStyle(.borderedProminent).disabled(
          m.address.isEmpty || (write && (m.value.isEmpty || m.dpt.isEmpty)))
      }
    }.formScreen().disabled(m.busy).interactiveDismissDisabled(m.busy)
      .monitorChange(of: [m.address, m.value, m.dpt]) { _ in m.frame = "" }
  }
}
