// SPDX-License-Identifier: GPL-3.0-only
import Foundation

// DNS-SD only suggests an HTTPS endpoint. Selection never sends a credential.
final class Nearby: NSObject, ObservableObject, NetServiceBrowserDelegate, NetServiceDelegate {
  @Published var hosts: [String: String] = [:]
  @Published var failed = false
  private let browser = NetServiceBrowser()
  private var services: [String: NetService] = [:]
  func start() {
    stop()
    failed = false
    browser.delegate = self
    browser.searchForServices(ofType: "_devknx._tcp.", inDomain: "local.")
  }
  func stop() {
    browser.stop()
    for service in services.values { service.stop() }
    services.removeAll()
    hosts.removeAll()
  }
  func netServiceBrowser(_ browser: NetServiceBrowser, didNotSearch errorDict: [String: NSNumber]) {
    failed = true
  }
  func netServiceBrowser(
    _ browser: NetServiceBrowser, didFind service: NetService, moreComing: Bool
  ) {
    services[service.name] = service
    service.delegate = self
    service.resolve(withTimeout: 5)
  }
  func netServiceBrowser(
    _ browser: NetServiceBrowser, didRemove service: NetService, moreComing: Bool
  ) {
    services.removeValue(forKey: service.name)?.stop()
    hosts[service.name] = nil
  }
  func netServiceDidResolveAddress(_ sender: NetService) {
    guard services[sender.name] === sender, let host = sender.hostName,
      (1...65535).contains(sender.port)
    else { return }
    var url = URLComponents()
    url.scheme = "https"
    url.host = host.hasSuffix(".") ? String(host.dropLast()) : host
    if sender.port != 443 { url.port = sender.port }
    hosts[sender.name] = url.url?.absoluteString
  }
}
