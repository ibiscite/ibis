import XCTest
@testable import IbisNative

final class IntegrationPaneTests: XCTestCase {
    @MainActor
    func testVaultSwitchForwardsOnlyTheOfferedActionAndShowsTheReply() async throws {
        let path = "/invented/Field Notes"
        let row = IntegrationVault(installed: false, name: "Field Notes", path: path, status: "Sin instalar",
                                   toggle: .setUpVault(path: path), update: nil)
        var requests: [IntegrationAction] = []
        let pane = IntegrationPane(.obsidianStatus) { action, before in
            requests.append(action)
            XCTAssertNil(before)
            return IntegrationResult(button: nil, copies: nil, docsServer: nil, problem: action == row.toggle ? "Error" : nil,
                                     status: "", vaults: [row], wordServer: nil)
        }
        pane.refresh()
        while pane.busy { await Task.yield() }
        let offered = try XCTUnwrap(pane.result?.vaults.first)
        XCTAssertEqual(offered, row)
        pane.ask(offered.toggle)
        pane.ask(offered.toggle)
        while pane.busy { await Task.yield() }
        XCTAssertEqual(requests, [.obsidianStatus, row.toggle])
        XCTAssertEqual(pane.result?.problem, "Error")
        XCTAssertEqual(pane.result?.vaults, [row])
    }
}
