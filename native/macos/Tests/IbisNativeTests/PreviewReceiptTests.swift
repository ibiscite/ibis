import XCTest
@testable import IbisNative

final class PreviewReceiptTests: XCTestCase {
    func testFileOpenCannotClaimALiveQuote() throws {
        let file = "/private/tmp/ibis-preview-\(getpid())-\(DispatchTime.now().uptimeNanoseconds).ibis-preview-request"
        defer { try? FileManager.default.removeItem(atPath: file) }
        let bytes = Data(#"{"target":{"kind":"quote","offer":"invented"}}"#.utf8)
        XCTAssertTrue(FileManager.default.createFile(atPath: file, contents: bytes, attributes: [.posixPermissions: 0o600]))
        XCTAssertNil(PreviewReceipt(file: file))
    }

    func testAnEvidenceTicketOpensByItselfAndStaysOutOfRecents() throws {
        let file = "/private/tmp/ibis-preview-\(getpid())-\(DispatchTime.now().uptimeNanoseconds).ibis-preview-request"
        defer { try? FileManager.default.removeItem(atPath: file) }
        func receipt(_ json: String) -> PreviewReceipt? {
            try? FileManager.default.removeItem(atPath: file)
            _ = FileManager.default.createFile(atPath: file, contents: Data(json.utf8), attributes: [.posixPermissions: 0o600])
            return PreviewReceipt(file: file)
        }
        let target = #""target":{"kind":"quote","offer":"evidence-invented"}"#
        for extra in [#""printed":"2""#, #""find":"30""#, #""library_file":"/invented/refs.bib""#] {
            XCTAssertNil(receipt("{\(target),\(extra)}"))
        }
        var opened: PreviewOpenRequest?
        XCTAssertTrue(try XCTUnwrap(receipt("{\(target)}")).answer { request, _ in opened = request })
        XCTAssertEqual(opened?.target, .quote(offer: "evidence-invented"))
        XCTAssertNil(try XCTUnwrap(opened).recent)
    }

    /// `ibis preview` leaves its request in /private/tmp and waits for the answer in the same file.
    func testTheCommandsRequestOpensAndIsAnswered() throws {
        let name = "ibis-preview-\(getpid())-\(DispatchTime.now().uptimeNanoseconds).ibis-preview-request"
        for folder in ["/private/tmp/", "/tmp/"] {
            let file = "/private/tmp/" + name
            defer { try? FileManager.default.removeItem(atPath: file) }
            let request = Data(#"{"target":{"kind":"file","path":"/invented/paper.pdf"},"printed":"12","find":null,"library_file":null}"#.utf8)
            XCTAssertTrue(FileManager.default.createFile(atPath: file, contents: request, attributes: [.posixPermissions: 0o600]))
            var opened: PreviewOpenRequest?
            XCTAssertTrue(try XCTUnwrap(PreviewReceipt(file: folder + name)).answer { request, _ in opened = request })
            XCTAssertEqual(opened?.target, .file(path: "/invented/paper.pdf"))
            XCTAssertEqual(opened?.printed, "12")
            XCTAssertEqual(try String(contentsOfFile: file, encoding: .utf8), "ibis preview\n")
        }
        XCTAssertNil(PreviewReceipt(file: "/invented/" + name))
    }
}
