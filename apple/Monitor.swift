// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Fabian Schmieder
import SwiftUI

struct Telegram: Identifiable, Decodable, Hashable {
  struct Metadata: Decodable, Hashable {
    enum CodingKeys: String, CodingKey {
      case value, dpts
      case groupName = "group_name"
    }
    let groupName: String?
    let value: String?
    let dpts: [String]
  }
  let id: Int64
  enum CodingKeys: String, CodingKey {
    case id, source, destination, service, direction, enrichment
    case rawCemi = "raw_cemi"
    case observedAtMs = "observed_at_ms"
  }
  let observedAtMs: Int64
  let source, destination, service, direction, rawCemi: String
  let enrichment: Metadata
  var date: Date { Date(timeIntervalSince1970: Double(observedAtMs) / 1000) }
  var title: String { enrichment.groupName ?? destination }
  var searchable: String {
    [
      source, destination, service, direction, rawCemi, title, enrichment.value ?? "",
      enrichment.dpts.joined(separator: " "),
    ].joined(separator: " ")
  }
  var symbol: String {
    switch enrichment.dpts.first {
    case "1.001", "DPT-1-1": return "lightbulb.fill"
    case "9.001", "DPT-9-1": return "thermometer"
    case "5.001", "DPT-5-1": return "window.shade.closed"
    default: return "arrow.left.arrow.right"
    }
  }
  var serviceName: String {
    switch service {
    case "Write": return String(localized: "Write")
    case "Read": return String(localized: "Read")
    case "Response": return String(localized: "Response")
    default: return service
    }
  }
  var reading: String {
    guard let value = enrichment.value else { return serviceName }
    return Self.displayValue(value, dpt: enrichment.dpts.first)
  }

  static func displayValue(_ value: String, dpt: String?) -> String {
    switch dpt {
    case "1.001", "DPT-1-1":
      if ["true", "1", "On"].contains(value) { return String(localized: "On") }
      if ["false", "0", "Off"].contains(value) { return String(localized: "Off") }
    case "9.001", "DPT-9-1":
      if let n = Double(value), n.isFinite { return n.formatted(.number.precision(.fractionLength(1))) + " °C" }
    case "5.001", "DPT-5-1":
      if let n = Double(value), n.isFinite {
        return n.formatted(.number.precision(.fractionLength(0...1))) + " %"
      }
    default: break
    }
    return value
  }
}

struct GroupObject: Decodable { let name, address, value, dpt: String }
struct Gateway: Decodable { let name, address, port, individual: String }
struct Reply: Decodable {
  let error, session, state, detail, frame: String?
  let rows: [Telegram]?
  let summary: String?
  let samples: [String]?
  let groups: [GroupObject]?
  let gateways: [Gateway]?
  let gap, running, enabled: Bool?
  let events, losses: Int?
  let archive, bind, endpoint: String?
}

@MainActor final class Monitor: ObservableObject {
  @Published var launchCommand = ""
  @Published var canConnect = false
  @Published var session = ""
  @Published var title = ""
  @Published var state = "offline"
  @Published var error: String?
  @Published var busy = false
  @Published var paused = false
  @Published var gap = false
  @Published var demo = false
  @Published var remoteCommands = false
  @Published var readOnly = false
  @Published var rows: [Telegram] = []
  @Published var groups: [GroupObject] = []
  @Published var gateways: [Gateway] = []
  @Published var query = ""
  @Published var selection: Telegram?
  @Published var sidebar = true
  @Published var olderRows: [Telegram] = []
  @Published var hasProject = false
  @Published var scope = "poll"
  @Published var matches: [Telegram] = []
  @Published var generation = 0
  @Published var detail = ""
  @Published var frame = ""
  @Published var address = ""
  @Published var dpt = ""
  @Published var value = ""
  @Published var showWrite = false
  @Published var showRead = false
  @Published var sheet = false
  @Published var endpoint = ""
  #if os(iOS)
    var client: Client?
    @Published var sessions: [String] = []
  #endif

  func call(_ op: String, _ extra: Fields = [:]) async throws -> Reply {
    try await RustCore.shared.call(["op": op, "session": session].merging(extra) { _, rhs in rhs })
  }

  func perform(_ work: @escaping @MainActor () async throws -> Void) {
    guard !busy else { return }
    busy = true
    error = nil
    Task {
      defer { busy = false }
      do { try await work() } catch {
        #if os(iOS)
          self.error = RecoveryPolicy.message(error)
        #else
          self.error = error.localizedDescription
        #endif
      }
    }
  }

  func start(_ fields: Fields) {
    perform {
      let response = try await self.call("open", fields)
      guard let id = response.session else {
        throw BridgeFailure(message: String(localized: "Could not start monitoring."))
      }
      self.demo = fields["demo"] == "1"
      self.readOnly = fields["offline"] == "1" || !(fields["host"] ?? "").isEmpty
      self.endpoint = fields["endpoint"] ?? ""
      self.title =
        self.demo
        ? String(localized: "Demo home")
        : (fields["database"].map { URL(fileURLWithPath: $0).lastPathComponent } ?? self.endpoint)
      self.state = self.demo ? "demo" : fields["offline"] == "1" ? "archive" : "retrying"
      if let file = fields["database"] { Recent.add(file) }
      self.session = id
    }
  }

  func finish() {
    let id = session
    generation += 1
    session = ""
    remoteCommands = false
    if id != "" && id != "https" {
      Task { _ = try? await RustCore.shared.call(["op": "close", "session": id]) }
    }
    #if os(iOS)
      client = nil
      sessions = []
    #endif
    selection = nil
    scope = "poll"
    olderRows = []
    hasProject = false
    rows.removeAll()
    matches.removeAll()
    groups.removeAll()
    query = ""
    error = nil
    detail = ""
    paused = false
    gap = false
    frame = ""
    address = ""
    value = ""
    dpt = ""
  }

  func follow() async {
    let id = session
    guard !id.isEmpty && !paused else { return }
    var failures = 0
    while !Task.isCancelled && session == id {
      do {
        let cursor = rows.last?.id ?? 0
        var batch: [Telegram] = []
        #if os(iOS)
          if id == "https", let client {
            let page = try await client.captures(endpoint, after: cursor)
            try Task.checkCancellation()
            if let first = page.items.first, first.id > cursor && first.id - cursor > 1 {
              gap = true
            }
            batch = page.items
            state = "connected"
            detail = ""
          } else {
            batch = try await nativeBatch(cursor)
          }
        #else
          batch = try await nativeBatch(cursor)
        #endif
        try Task.checkCancellation()
        if failures > 0 { gap = true }
        failures = 0
        if !batch.isEmpty {
          let fresh = batch.filter { $0.id > cursor }.sorted { $0.id < $1.id }
          rows.append(contentsOf: fresh)
          if rows.count > 5000 { rows.removeFirst(rows.count - 5000) }
        }
        try await Task.sleep(
          nanoseconds: id == "https" && batch.count < 500
            ? 1_500_000_000
            : UInt64(
              max(
                0.35,
                min(2, UserDefaults.standard.object(forKey: "monitor.interval") as? Double ?? 0.5))
                * 1e9))
      } catch {
        guard !Task.isCancelled && session == id else { return }
        frame = ""
        state = "retrying"
        #if os(iOS)
          detail = RecoveryPolicy.message(error)
          if id == "https" && !RecoveryPolicy.canRetry(error) {
            state = "offline"
            return
          }
        #else
          detail = error.localizedDescription
        #endif
        failures = min(failures + 1, 5)
        try? await Task.sleep(nanoseconds: UInt64(min(30, 1 << failures)) * 1_000_000_000)
      }
    }
  }

  private func nativeBatch(_ cursor: Int64) async throws -> [Telegram] {
    if !hasProject && !session.hasPrefix("direct-") && !demo && (!readOnly || state == "archive") {
      let project = try? await call("project")
      try Task.checkCancellation()
      groups = project?.groups ?? []
      hasProject = project != nil
    }
    let response = try await call("poll", ["after": String(cursor)])
    try Task.checkCancellation()
    #if os(iOS)
      if session.hasPrefix("direct-"), state != "connected", response.state == "connected",
        endpoint.hasPrefix("tunnel://") {
        let key = "knx.history"
        let entry = String(endpoint.dropFirst("tunnel://".count))
        var recents = UserDefaults.standard.stringArray(forKey: key) ?? []
        recents.removeAll { $0 == entry }
        UserDefaults.standard.set([entry] + Array(recents.prefix(4)), forKey: key)
      }
    #endif
    if state != "archive" { state = demo ? "demo" : response.state ?? "offline" }
    if state != "connected" && !demo { frame = "" }
    detail = ["offline", "retrying"].contains(state) ? response.detail ?? "" : ""
    if response.gap == true { gap = true }
    if let latest = response.groups { groups = latest }
    return response.rows ?? []
  }

  func action(_ op: String, extra: Fields = [:]) {
    perform {
      _ = try await self.call(op, extra)
      self.generation += 1
    }
  }

  func prepare(_ row: Telegram?) {
    address = row?.destination ?? ""
    dpt = row?.enrichment.dpts.first ?? ""
    value = dpt.isEmpty ? "" : row?.enrichment.value ?? ""
    frame = ""
    showWrite = true
  }

  func named(_ name: String) -> String {
    guard demo else { return name }
    switch name {
    case "Living room ceiling": return String(localized: "Living room light")
    case "Kitchen pendant": return String(localized: "Kitchen light")
    case "Living room blind position": return String(localized: "Living room blinds")
    case "Bedroom blind position": return String(localized: "Bedroom blinds")
    case "Living room temperature": return String(localized: "Living room temperature")
    default: return name
    }
  }
}

struct Workspace: View {
  let options: Fields
  @StateObject private var model = Monitor()
  @Environment(\.scenePhase) private var phase
  @State private var initialized = false
  @State private var guide = false
  @State private var preferences = false
  @AppStorage("monitor.startDemo") var demoAtLaunch = false

  var body: some View {
    Group {
      #if os(iOS)
        NavigationStack {
          MobileConnection().toolbar(.hidden, for: .navigationBar)
            .navigationDestination(
              isPresented: Binding(
                get: { !model.session.isEmpty }, set: { if !$0 { model.finish() } })
            ) {
              Traffic()
            }
        }
      #else
        if model.session.isEmpty {
          Connection().navigationTitle("")
        } else {
          HSplitView {
            if model.sidebar {
              Sidebar().frame(minWidth: 185, idealWidth: 212, maxWidth: 225)
                .background(Color(nsColor: .controlBackgroundColor))
            }
            Traffic().frame(minWidth: 525)
          }
          .toolbar {
            ToolbarItem(placement: .navigation) {
              Button {
                model.sidebar.toggle()
              } label: {
                Label("Toggle sidebar", systemImage: "sidebar.left")
              }

            }
          }
        }
      #endif
    }
    .environmentObject(model)
    .focusedSceneValue(
      \.launcher,
      MonitorActions(
        disabled: model.busy || !model.session.isEmpty
          ? ["demo", "discover", "connect", "open"] : model.canConnect ? [] : ["connect"]
      ) { id in
        if id == "guide" {
          guide = true
        } else if id == "preferences" {
          preferences = true
        } else if model.session.isEmpty {
          model.launchCommand = id
        }
      }
    )
    .sheet(isPresented: $guide) { Guide() }
    .sheet(isPresented: $preferences) { MonitorPreferences() }
    .onAppear {
      guard !initialized else { return }
      initialized = true
      if options["demo"] == "1"
        || (demoAtLaunch && options["port"] == nil && (options["database"] ?? "").isEmpty
          && options["smoke"] != "1")
      {
        model.start(["demo": "1"])
      } else if let file = options["database"], !file.isEmpty {
        model.start(["offline": "1", "database": file])
      }
    }
    .task(id: "\(model.session)-\(model.paused)-\(model.generation)-\(phase)") {
      #if os(iOS)
        guard phase == .active else { return }
      #endif
      await model.follow()
    }
    .onDisappear { model.finish() }
  }
}

#if os(macOS)
  struct Connection: View {
    @EnvironmentObject var model: Monitor
    @AppStorage("monitor.address") private var address = ""
    @State private var port = "3671"
    @State private var host = ""
    @State private var mode = 0
    @State private var searched = false
    var ready: Bool {
      !address.isEmpty && !port.isEmpty && (mode != 2 || !host.isEmpty)
    }
    func connect() {
      guard ready else { return }
      let endpoint = (mode == 1 ? "router://" : "tunnel://") + address + ":" + port
      model.start(
        mode == 2 ? ["endpoint": endpoint, "host": host] : ["endpoint": endpoint])
    }
    @State private var homeGuide = false
    @State private var homeSettings = false
    func launch(_ id: String) {
      guard !id.isEmpty else { return }
      if id == "guide" { homeGuide = true }
      if id == "preferences" { homeSettings = true }
      model.launchCommand = ""
      if id == "demo" { model.start(["demo": "1"]) }
      if id == "connect" { connect() }
      if id == "discover" {
        mode = 0
        model.perform {
          model.gateways = try await model.call("discover").gateways ?? []
          searched = true
        }
      }
      if id == "open" {
        let panel = NSOpenPanel()
        if panel.runModal() == .OK, let url = panel.url {
          model.start(["database": url.path, "offline": "1"])
        }
      }
      if id.hasPrefix("recent:") {
        model.start(["database": String(id.dropFirst(7)), "offline": "1"])
      }
    }

    private var heading: some View {
      Heading(
        icon: "house.and.flag.fill", title: "Building monitor",
        subtitle: "Follow KNX activity and inspect individual telegrams.")
    }

    private var controls: some View {
      VStack(spacing: 18) {
        VStack(spacing: 14) {
          Picker("Connection", selection: $mode) {
            Text("Gateway").tag(0)
            Text("Routing").tag(1)
            Text("Remote").tag(2)
          }.pickerStyle(.segmented).labelsHidden()
          if mode == 0 {
            Button {
              model.perform {
                model.gateways = try await model.call("discover").gateways ?? []
                searched = true
              }
            } label: {
              Label("Find gateways", systemImage: "antenna.radiowaves.left.and.right")
            }
            .disabled(model.busy)
            if searched && model.gateways.isEmpty {
              Text("No gateway replied. Check the local network or enter an IP address.").font(
                .callout
              ).foregroundStyle(.secondary)
            }
            ForEach(model.gateways, id: \.address) { item in
              Button {
                address = item.address
                port = item.port
              } label: {
                HStack {
                  Text(item.name)
                  Spacer()
                  Text(item.individual + " · " + item.address).monospacedDigit()
                }
              }
            }
          }
          if mode == 2 { TextField("SSH host", text: $host) }
          HStack {
            TextField(mode == 1 ? "Multicast address" : "Gateway IP address", text: $address)
            TextField("Port", text: $port).frame(width: 84)
          }
          PrimaryAction(label: mode == 2 ? "Watch live traffic" : "Connect", busy: model.busy) {
            connect()
          }.disabled(address.isEmpty || port.isEmpty || (mode == 2 && host.isEmpty))
        }.connectionCard().textFieldStyle(.roundedBorder)
        if let error = model.error { Notice(reason: error) }
        Button {
          model.start(["demo": "1"])
        } label: {
          Label("Explore the demo home", systemImage: "play.circle.fill")
        }.buttonStyle(.borderless).disabled(model.busy)
        Button {
          let panel = NSOpenPanel()
          if panel.runModal() == .OK, let url = panel.url {
            model.start(["database": url.path, "offline": "1"])
          }
        } label: {
          Label("Open saved capture…", systemImage: "folder")
        }.buttonStyle(.borderless)
      }
    }

    var body: some View {
      GeometryReader { available in
        ScrollView {
          Group {
            VStack(spacing: 18) {
              heading
              controls
            }.frame(maxWidth: 436)
          }.padding(24).frame(
            maxWidth: .infinity, minHeight: available.size.height,
            alignment: .center)
        }
      }
      .sheet(isPresented: $homeGuide) { Guide() }
      .sheet(isPresented: $homeSettings) { MonitorPreferences() }
      .onAppear { model.canConnect = ready }
      .monitorChange(of: ready) { model.canConnect = $0 }
      .monitorChange(of: model.launchCommand, perform: launch)
    }
  }
#endif
