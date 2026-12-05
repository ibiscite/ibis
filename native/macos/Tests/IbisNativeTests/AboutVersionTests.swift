import XCTest
@testable import IbisNative

final class AboutVersionTests: XCTestCase {
    func testCopyVersionNamesThePackageAndCommitOnOneLine() {
        XCTAssertEqual(AboutVersion.line([
            "CFBundleShortVersionString": "1.2.3",
            "CFBundleVersion": "456",
            "IbisBuildCommit": "123abcd"
        ]), "1.2.3 (123abcd)")
    }
}
