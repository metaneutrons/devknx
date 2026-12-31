import Darwin
// SPDX-License-Identifier: GPL-3.0-only
import SwiftUI

struct MobileConnection: View {
  @EnvironmentObject private var model: Monitor
  @StateObject private var nearby = Nearby()
  @State private var recents: [String] = []
  @State private var remote = false
  @State private var routing = false
  @AppStorage("knx.gateway") private var gateway = ""
  @AppStorage("knx.port") private var port = "3671"
  @AppStorage("knx.multicast") private var multicast = "224.0.23.12"
  @State private var server = ""
  @State private var token = ""
  @State private var allowCommands = false
  @State private var searched = false
  @State private var scanned = false
  @State private var guide = false
  @State private var preferences = false
  @State private var scanning = false
  @Environment(\.dynamicTypeSize) private var size

  private var validIP: Bool {
    var ip = in_addr()
    guard inet_pton(AF_INET, routing ? multicast : gateway, &ip) == 1 else { return false }
    let raw = UInt32(bigEndian: ip.s_addr)
    let first = raw >> 24
    return routing ? (224...239).contains(first) : (1...223).contains(first)
  }

  private var ready: Bool {
    if remote {
      return !server.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && !token.isEmpty
    }
    return validIP && (UInt16(port) ?? 0) > 0
  }

  private func connect() {
    guard ready && !model.busy else { return }
    if !remote {
      let endpoint = (routing ? "router://" + multicast : "tunnel://" + gateway) + ":" + port
      model.start(["endpoint": endpoint])
      return
    }
    let url = server
    let credential = token
    model.perform {
      let client = try Client(address: url, token: credential)
      let sessions = try await client.sessions()
      guard remote, server == url, token == credential else { return }
      UserDefaults.standard.set(client.base.absoluteString, forKey: "knx.monitor")
      model.sessions = sessions
      model.client = client
      searched = true
    }
  }

  private func reset() {
    guard model.session.isEmpty else { return }
    model.error = nil
    model.sessions = []
    model.client = nil
    searched = false
    allowCommands = false
  }

  private func discover() {
    #if KNX_MULTICAST
      guard !scanning else { return }
      scanning = true
      Task {
        defer { scanning = false }
        do {
          model.gateways = try await model.call("discover").gateways ?? []
          scanned = true
        } catch {
          if !remote { model.error = RecoveryPolicy.message(error) }
        }
      }
    #endif
  }

  private func choice(
    _ name: LocalizedStringKey, _ hint: LocalizedStringKey, _ icon: String, isRemote: Bool
  ) -> some View {
    Button {
      remote = isRemote
    } label: {
      HStack(spacing: 12) {
        Image(systemName: icon).font(.title2).foregroundStyle(.tint).frame(width: 32)
        VStack(alignment: .leading, spacing: 4) {
          Text(name).font(.headline)
          Text(hint).font(.subheadline).foregroundStyle(.secondary)
        }.fixedSize(horizontal: false, vertical: true)
        Spacer()
        if remote == isRemote { Image(systemName: "checkmark.circle.fill").foregroundStyle(.tint) }
      }.padding(16).background(
        remote == isRemote
          ? Color.accentColor.opacity(0.13) : Color(uiColor: .secondarySystemGroupedBackground),
        in: RoundedRectangle(cornerRadius: 18))
    }.buttonStyle(.plain).accessibilityAddTraits(remote == isRemote ? .isSelected : [])
  }

  private var modes: some View {
    VStack(alignment: .leading, spacing: 12) {
      choice("KNX bus", "Direct via IP gateway", "network", isRemote: false)
      choice("Remote", "Existing devknx session", "desktopcomputer", isRemote: true)
    }
  }

  private var bus: some View {
    VStack(alignment: .leading, spacing: 16) {
      #if KNX_MULTICAST
        Picker("Connection", selection: $routing) {
          Text("Tunnel").tag(false)
          Text("Routing").tag(true)
        }.pickerStyle(.segmented)
      #endif
      HStack(alignment: .top, spacing: 12) {
        VStack(alignment: .leading, spacing: 8) {
          Text(routing ? "Multicast address" : "Gateway IP address").font(
            .subheadline.weight(.medium))
          TextField(routing ? "224.0.23.12" : "192.168.1.20", text: routing ? $multicast : $gateway)
            .keyboardType(.numbersAndPunctuation).autocorrectionDisabled()
            .textInputAutocapitalization(.never)
            .accessibilityLabel(routing ? "Multicast address" : "Gateway IP address")
        }
        VStack(alignment: .leading, spacing: 8) {
          Text("Port").font(.subheadline.weight(.medium))
          TextField("3671", text: $port).keyboardType(.numberPad).accessibilityLabel("Port")
        }.frame(width: 86)
      }
      if !(routing ? multicast : gateway).isEmpty && !ready {
        Text("Check the IPv4 address and port (1–65535).").foregroundStyle(.secondary).font(
          .footnote)
      }
      PrimaryAction(label: "Connect", busy: model.busy, action: connect).disabled(!ready)
      #if KNX_MULTICAST
        if !routing {
          Divider()
          Button(action: discover) {
            HStack {
              Label("Find gateways", systemImage: "antenna.radiowaves.left.and.right")
              Spacer()
              if scanning { ProgressView() }
            }
          }.disabled(scanning || model.busy)
          if scanned && !scanning && model.gateways.isEmpty {
            Text("No gateway replied. Check the local network or enter an IP address.").font(
              .callout
            ).foregroundStyle(.secondary)
          }
          ForEach(model.gateways, id: \.address) { item in
            Button {
              gateway = item.address
              port = item.port
            } label: {
              HStack {
                Text(item.name)
                Spacer()
                Text(item.address + ":" + item.port).monospacedDigit()
              }
            }
          }
        }
      #endif
    }
  }

  private var daemon: some View {
    VStack(alignment: .leading, spacing: 14) {
      ForEach(nearby.hosts.keys.sorted(), id: \.self) { name in
        if let url = nearby.hosts[name] {
          Button {
            token = ""
            server = url
          } label: {
            VStack(alignment: .leading) {
              Label(name, systemImage: "server.rack")
              Text(url).font(.caption)
            }
          }
        }
      }
      if nearby.hosts.isEmpty {
        Label(
          nearby.failed
            ? "Check local network access in Settings."
            : "No nearby service yet. Enter an HTTPS address or search again.",
          systemImage: "bonjour"
        )
        .font(.subheadline).foregroundStyle(.secondary)
      }
      Button("Search again") { nearby.start() }
      Divider()
      Text("HTTPS monitor address").font(.subheadline.weight(.medium))
      TextField("devknx.local", text: $server).hostField().keyboardType(.URL)
      Text("Access token").font(.subheadline.weight(.medium))
      SecureField("", text: $token).accessibilityLabel("Access token").hostField().submitLabel(.go).onSubmit(connect)
      PrimaryAction(label: "Find sessions", busy: model.busy, action: connect).disabled(!ready)
      if searched && model.sessions.isEmpty {
        Text("No active sessions. Connect a gateway on the host first.")
      }
      if !model.sessions.isEmpty {
        Toggle("Allow bus commands", isOn: $allowCommands)
        ForEach(model.sessions, id: \.self) { url in
          Button {
            model.title = url
            model.endpoint = url
            model.readOnly = true
            model.remoteCommands = allowCommands
            model.demo = false
            model.session = "https"
            token = ""
            allowCommands = false
          } label: {
            Label(url, systemImage: "arrow.right.circle.fill")
          }
        }
      }
    }
    .onAppear { nearby.start() }.onDisappear { nearby.stop() }
  }

  private var connection: some View {
    VStack(alignment: .leading, spacing: 16) {
      Text(remote ? "Remote" : "KNXnet/IP").font(.title2.bold()).accessibilityAddTraits(.isHeader)
      if remote { daemon } else { bus }
      if let error = model.error { Notice(reason: error) }
    }.textFieldStyle(.roundedBorder).padding(20)
      .background(
        Color(uiColor: .secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 22))
  }

  @ViewBuilder private var recentGateways: some View {
    if !recents.isEmpty && !remote {
      VStack(alignment: .leading, spacing: 14) {
        HStack {
          Text("Recent gateways").font(.headline)
          Spacer()
          Button("Clear") {
            UserDefaults.standard.removeObject(forKey: "knx.history")
            recents = []
          }.font(.subheadline)
        }
        ForEach(recents, id: \.self) { item in
          Button {
            guard let url = URL(string: "tunnel://" + item), let ip = url.host,
              let number = url.port
            else { return }
            gateway = ip
            port = String(number)
            routing = false
            model.start(["endpoint": "tunnel://" + item])
          } label: {
            HStack {
              Label(item, systemImage: "clock")
              Spacer()
              Image(systemName: "arrow.right.circle")
            }
          }.disabled(model.busy)
        }
      }.padding(18).background(
        Color(uiColor: .secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 20))
    }
  }

  private var demo: some View {
    Button {
      model.start(["demo": "1"])
    } label: {
      Label("Explore the demo home", systemImage: "play.circle.fill")
    }.buttonStyle(.bordered).controlSize(.large).disabled(model.busy)
  }

  var body: some View {
    GeometryReader { geo in
      let tablet = geo.size.width >= 700 && !size.isAccessibilitySize
      let wide = tablet && geo.size.width > geo.size.height
      ScrollView {
        VStack(alignment: .leading, spacing: 20) {
          HStack(spacing: 12) {
            Text("Connect to KNX").font(.largeTitle.bold()).accessibilityAddTraits(.isHeader)
            Spacer(minLength: 0)
            HStack(spacing: 0) {
              Button {
                guide = true
              } label: {
                Label("Quick start", systemImage: "questionmark.circle").frame(minWidth: 44, minHeight: 44)
              }
              Button {
                preferences = true
              } label: {
                Label("Settings…", systemImage: "gearshape").frame(minWidth: 44, minHeight: 44)
              }
            }.labelStyle(.iconOnly).buttonStyle(.borderless)
          }
          if tablet && !wide {
            HStack(alignment: .top, spacing: 14) {
              choice("KNX bus", "Direct via IP gateway", "network", isRemote: false)
              choice("Remote", "Existing devknx session", "desktopcomputer", isRemote: true)
            }
            connection
            recentGateways
            NetworkStatus()
            demo
          } else if wide {
            HStack(alignment: .top, spacing: 24) {
              VStack(alignment: .leading, spacing: 20) {
                modes
                demo
              }.frame(width: min(320, geo.size.width * 0.34))
              VStack(spacing: 16) {
                connection
                recentGateways
                NetworkStatus()
              }
            }
          } else {
            Picker("Connection", selection: $remote) {
              Text("KNX bus").tag(false)
              Text("Remote").tag(true)
            }.pickerStyle(.segmented)
            connection
            recentGateways
            NetworkStatus()
            demo
          }
        }.frame(maxWidth: wide ? 1050 : 680).padding(tablet ? 28 : 16)
          .frame(maxWidth: .infinity, alignment: .top)
      }.scrollDismissesKeyboard(.interactively)
    }
    .background(Color(uiColor: .systemGroupedBackground))
    .onAppear {
      if server.isEmpty { server = UserDefaults.standard.string(forKey: "knx.monitor") ?? "" }
      recents = UserDefaults.standard.stringArray(forKey: "knx.history") ?? []
      #if DEBUG
        if ProcessInfo.processInfo.arguments.contains("--remote-screen") { remote = true }
        if ProcessInfo.processInfo.arguments.contains("--loopback-screen") {
          model.start(["endpoint": "tunnel://127.0.0.1:43671"])
        }
      #endif
    }
    .sheet(isPresented: $guide) { Guide() }
    .sheet(isPresented: $preferences) { MonitorPreferences() }
    .onChange(of: model.session) {
      if model.session.isEmpty { reset() }
    }
    .onChange(of: server) {
      token = ""
      reset()
    }
    .onChange(of: token) { reset() }
    .onChange(of: remote) {
      token = ""
      reset()
    }
    .onChange(of: ready, initial: true) { model.canConnect = ready }
    .onChange(of: model.launchCommand) {
      let id = model.launchCommand
      model.launchCommand = ""
      switch id {
      case "guide": guide = true
      case "preferences": preferences = true
      case "demo": model.start(["demo": "1"])
      case "connect": connect()
      case "discover": if remote { nearby.start() } else { discover() }
      default: break
      }
    }
  }
}
