// SPDX-License-Identifier: GPL-3.0-only
import XCTest

final class ConnectionTests: XCTestCase {
  @MainActor func testCompactExport() {
    let app = XCUIApplication()
    app.launchArguments = ["-AppleLanguages", "(de)", "-AppleLocale", "de_DE", "--demo"]
    app.launch()
    let share = app.buttons["Teilen…"].firstMatch
    XCTAssertTrue(share.waitForExistence(timeout: 10))
    share.tap()
    let copy = app.buttons["Sichtbare Telegramme kopieren"]
    XCTAssertTrue(copy.waitForExistence(timeout: 5))
    let capture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
    capture.name = "Export"
    capture.lifetime = .keepAlways
    add(capture)
    let done = app.buttons["Fertig"]
    XCTAssertTrue(done.isHittable)
    done.tap()
    XCTAssertTrue(copy.waitForNonExistence(timeout: 5))
  }

  @MainActor func testDirectIsDefaultAndRemoteIsOptional() {
    let app = XCUIApplication()
    app.launchArguments = [
      "-AppleLanguages", "(de)", "-AppleLocale", "de_DE", "-monitor.startDemo", "NO",
    ]
    app.launch()
    let device = XCUIDevice.shared
    let original = device.orientation
    defer { device.orientation = original }
    device.orientation = .landscapeLeft
    let ip = app.textFields["IP-Adresse des Gateways"]
    XCTAssertTrue(ip.waitForExistence(timeout: 10))
    XCTAssertFalse(app.secureTextFields.firstMatch.exists)
    let port = app.textFields["Port"]
    XCTAssertEqual(port.value as? String, "3671")
    let capture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
    capture.name = "Direct"
    capture.lifetime = .keepAlways
    add(capture)
    let remote = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "Fernzugriff"))
      .firstMatch
    XCTAssertTrue(remote.waitForExistence(timeout: 5))
    remote.tap()
    XCTAssertTrue(app.secureTextFields.firstMatch.waitForExistence(timeout: 5))
    XCTAssertFalse(ip.exists)
    let daemon = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
    daemon.name = "Remote"
    daemon.lifetime = .keepAlways
    add(daemon)
  }
}
