// SPDX-License-Identifier: GPL-3.0-only
import Network
import SwiftUI

/// The active link is a diagnostic hint, never a claim that the bus answered.
final class LocalNetwork: ObservableObject {
  @Published var link: NWInterface.InterfaceType?
  @Published var address = ""
  private let monitor = NWPathMonitor()

  init() {
    monitor.pathUpdateHandler = { [weak self] path in
      let interface = path.availableInterfaces.first {
        ($0.type == .wifi || $0.type == .wiredEthernet) && path.usesInterfaceType($0.type)
      }
      DispatchQueue.main.async {
        self?.link = interface?.type
        self?.address = interface.map { Self.ip($0.name) } ?? ""
      }
    }
    monitor.start(queue: .main)
  }

  deinit { monitor.cancel() }

  private static func ip(_ name: String) -> String {
    var head: UnsafeMutablePointer<ifaddrs>?
    guard getifaddrs(&head) == 0, let head else { return "" }
    defer { freeifaddrs(head) }
    var cursor: UnsafeMutablePointer<ifaddrs>? = head
    while let record = cursor?.pointee {
      cursor = record.ifa_next
      guard let addr = record.ifa_addr, addr.pointee.sa_family == AF_INET,
        String(cString: record.ifa_name) == name
      else { continue }
      var host = [CChar](repeating: 0, count: Int(NI_MAXHOST))
      if getnameinfo(
        addr, socklen_t(addr.pointee.sa_len), &host, socklen_t(host.count), nil, 0, NI_NUMERICHOST)
        == 0
      {
        return String(
          decoding: host.prefix { $0 != 0 }.map { UInt8(bitPattern: $0) }, as: UTF8.self)
      }
    }
    return ""
  }
}

struct NetworkStatus: View {
  @StateObject private var network = LocalNetwork()
  var body: some View {
    HStack(spacing: 14) {
      Image(
        systemName: network.link == nil
          ? "wifi.slash" : network.link == .wifi ? "wifi" : "cable.connector"
      )
      .font(.title2).foregroundStyle(network.link == nil ? Color.orange : Color.teal)
      VStack(alignment: .leading, spacing: 4) {
        Text("Local network").font(.headline)
        if let link = network.link {
          Text(
            verbatim: [link == .wifi ? "Wi-Fi" : "Ethernet", network.address].filter { !$0.isEmpty }
              .joined(separator: " · ")
          ).monospacedDigit()
        } else {
          Text("Check Wi-Fi, Ethernet or VPN.").foregroundStyle(.secondary)
        }
      }
      Spacer()
      Button {
        if let url = URL(string: UIApplication.openSettingsURLString) {
          UIApplication.shared.open(url)
        }
      } label: {
        Label("Settings…", systemImage: "slider.horizontal.3").labelStyle(.iconOnly)
      }
      .buttonStyle(.bordered).accessibilityLabel("Network settings")
    }.font(.subheadline).padding(18).background(
      Color(uiColor: .secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 20))
  }
}
