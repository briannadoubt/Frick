import XCTest

final class SharedListTests: XCTestCase {
    @MainActor
    func testSessionAndSync() async throws {
        let app = XCUIApplication()
        app.launch()
        if app.buttons["Sign out"].waitForExistence(timeout: 2) {
            app.buttons["Sign out"].tap()
        }
        let handle = "test" + UUID().uuidString.prefix(8).lowercased()
        let password = UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased()
        var signup = URLRequest(url: URL(string: "http://127.0.0.1:__PORT__/auth/signup")!)
        signup.httpMethod = "POST"
        signup.setValue("application/json", forHTTPHeaderField: "Content-Type")
        signup.httpBody = try JSONSerialization.data(withJSONObject: [
            "handle": handle, "displayName": handle, "password": password
        ])
        let (_, response) = try await URLSession.shared.data(for: signup)
        XCTAssertEqual((response as? HTTPURLResponse)?.statusCode, 201)
        let identity = app.textFields["Handle"]
        XCTAssertTrue(identity.waitForExistence(timeout: 8))
        identity.tap()
        identity.typeText(handle)
        let secret = app.secureTextFields["Password"]
        secret.tap()
        secret.typeText(password)
        app.buttons["Sign in"].tap()
        XCTAssertTrue(app.staticTexts["Connected"].waitForExistence(timeout: 12))
        let item = "Item " + UUID().uuidString.prefix(6)
        app.textFields["New item"].tap()
        app.textFields["New item"].typeText(String(item))
        app.buttons["Add"].tap()
        XCTAssertTrue(app.staticTexts[String(item)].waitForExistence(timeout: 12))
        app.terminate()
        app.launch()
        XCTAssertTrue(app.staticTexts["Connected"].waitForExistence(timeout: 12))
        XCTAssertTrue(app.staticTexts[String(item)].waitForExistence(timeout: 12))
    }
}
