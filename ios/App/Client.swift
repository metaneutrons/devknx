// SPDX-License-Identifier: GPL-3.0-only
import Foundation

struct CapturePage: Decodable {
  let items: [Telegram]
  enum CodingKeys: String, CodingKey {
    case items
    case nextAfter = "next_after"
  }
  let nextAfter: Int64
}

private final class NoRedirect: NSObject, URLSessionTaskDelegate {
  func urlSession(
    _ session: URLSession, task: URLSessionTask,
    willPerformHTTPRedirection response: HTTPURLResponse,
    newRequest request: URLRequest,
    completionHandler: @escaping (URLRequest?) -> Void
  ) {
    completionHandler(nil)
  }
}

struct Client {
  let base: URL
  let token: String
  private static let session = URLSession(
    configuration: .ephemeral, delegate: NoRedirect(), delegateQueue: nil)

  init(address: String, token: String) throws {
    let entered = address.trimmingCharacters(in: .whitespacesAndNewlines)
    let target = entered.contains("://") ? entered : "https://" + entered
    guard !entered.hasPrefix("/"), let url = URL(string: target),
      url.scheme?.lowercased() == "https", !(url.host ?? "").isEmpty,
      url.user == nil, url.password == nil, url.query == nil, url.fragment == nil,
      !token.isEmpty, !token.contains(where: { $0.isNewline })
    else {
      throw URLError(.badURL)
    }
    self.base = url
    self.token = token
  }

  private func requestJSON<T: Decodable>(
    _ path: String, query: [URLQueryItem] = [], body: [String: String]? = nil
  ) async throws -> T {
    var request = URLRequest(url: base.appending(path: path).appending(queryItems: query))
    if let body {
      request.httpMethod = "POST"
      request.setValue("application/json", forHTTPHeaderField: "Content-Type")
      request.httpBody = try JSONEncoder().encode(body)
    }
    request.timeoutInterval = 15
    request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
    let (data, response) = try await Self.session.data(for: request)
    guard let http = response as? HTTPURLResponse else { throw URLError(.badServerResponse) }
    guard http.statusCode == 200 else {
      throw NSError(
        domain: "devknx", code: http.statusCode,
        userInfo: [
          NSLocalizedDescriptionKey: "HTTP \(http.statusCode)"
        ])
    }
    return try JSONDecoder().decode(T.self, from: data)
  }

  private struct Preview: Decodable {
    enum CodingKeys: String, CodingKey {
      case transmitted
      case rawCemi = "raw_cemi"
    }
    let rawCemi: String
    let transmitted: Bool
  }
  private struct Receipt: Decodable {}
  func operate(_ operation: String, endpoint: String, fields: [String: String]) async throws
    -> String
  {
    var payload = ["endpoint": endpoint, "address": fields["address"] ?? ""]
    if operation == "read" {
      let _: Receipt = try await requestJSON("v1/operations/read", body: payload)
      return ""
    }
    guard operation == "preview" || operation == "write" else { throw URLError(.unsupportedURL) }
    payload["value"] = fields["value"]
    payload["dpt"] = fields["dpt"]
    let preview: Preview = try await requestJSON("v1/operations/preview", body: payload)
    guard !preview.transmitted, !preview.rawCemi.isEmpty else {
      throw URLError(.badServerResponse)
    }
    if operation == "preview" { return preview.rawCemi }
    guard fields["frame"] == preview.rawCemi else {
      throw BridgeFailure(message: String(localized: "The telegram changed. Preview it again."))
    }
    try Task.checkCancellation()
    let _: Receipt = try await requestJSON("v1/operations/typed-write", body: payload)
    return ""
  }

  func sessions() async throws -> [String] {
    let response: SessionList = try await requestJSON("v1/sessions")
    return response.sessions.map(\.endpoint)
  }

  func captures(_ endpoint: String, after: Int64) async throws -> CapturePage {
    try await requestJSON(
      "v1/captures",
      query: [
        .init(name: "endpoint", value: endpoint),
        .init(name: "after", value: String(after)),
        .init(name: "limit", value: "500"),
      ])
  }
}

private struct SessionList: Decodable {
  struct Session: Decodable { let endpoint: String }
  let sessions: [Session]
}

enum RecoveryPolicy {
  static func canRetry(_ error: Error) -> Bool {
    if let network = error as? URLError {
      return [
        .timedOut, .cannotFindHost, .cannotConnectToHost, .networkConnectionLost,
        .dnsLookupFailed, .notConnectedToInternet,
      ].contains(network.code)
    }
    let http = error as NSError
    return http.domain == "devknx" && [500, 502, 503, 504].contains(http.code)
  }

  static func message(_ error: Error) -> String {
    if canRetry(error) {
      return String(localized: "Monitor unavailable. Check Wi-Fi, VPN and server availability.")
    }
    if let url = error as? URLError {
      switch url.code {
      case .badURL:
        return String(localized: "Enter the HTTPS address of the monitor and its access token.")
      case .serverCertificateUntrusted, .serverCertificateHasBadDate, .secureConnectionFailed:
        return String(localized: "Check the server certificate, hostname and device time.")
      default: return url.localizedDescription
      }
    }
    let http = error as NSError
    if http.domain == "devknx" {
      switch http.code {
      case 403:
        return String(
          localized:
            "The server denied this operation. Check access rights and remote write settings.")
      case 401:
        return String(localized: "Access denied. Return to devknx and check your token.")
      case 404:
        return String(localized: "Check the HTTPS address, then find active sessions again.")
      default: break
      }
    }
    return error.localizedDescription
  }
}
