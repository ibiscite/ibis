import CIbisNative
import XCTest
@testable import IbisNative

/// The Mac's words follow the engine's negotiation, not a guess of its own.
final class PickerLanguageTests: XCTestCase {
    func testTheEngineChoosesFromTheSystemsLanguages() {
        XCTAssertEqual(PickerWords.negotiate(["en-GB"]), .enUS)
        XCTAssertEqual(PickerWords.negotiate(["en_AU.UTF-8"]), .enUS)
        // A language Ibis lacks gives way to the next one the person reads.
        XCTAssertEqual(PickerWords.negotiate(["tlh", "en-IN"]), .enUS)
    }

    func testNoLanguageIbisHasStillGivesEnglish() {
        XCTAssertEqual(PickerWords.negotiate([]), .enUS)
        XCTAssertEqual(PickerWords.negotiate(["tlh"]), .enUS)
    }

    func testTheEngineAnswersWithItsOwnTag() {
        XCTAssertEqual(answer("[\"en-GB\"]", capacity: 64), "en-US")
        XCTAssertNil(answer("not a list", capacity: 64))
        XCTAssertNil(answer("[\"en-GB\"]", capacity: 4))
    }

    private func answer(_ preferred: String, capacity: Int) -> String? {
        var bytes = [UInt8](repeating: 0, count: capacity)
        let length = withUtf8(preferred) { ibis_native_language($0, &bytes, bytes.count) }
        return length == 0 ? nil : String(decoding: bytes.prefix(length), as: UTF8.self)
    }
}
