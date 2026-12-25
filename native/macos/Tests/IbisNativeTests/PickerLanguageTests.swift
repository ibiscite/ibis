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

    /// macOS picks the app's .lproj, which words Shortcuts, permission prompts and the
    /// Services menu, by its own rules. Ibis's windows must land on the same language.
    func testTheEngineAgreesWithTheLocalizationMacOSPicks() throws {
        // Those the app lists, as the engine offers them.
        let package = URL(filePath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent()
        let info = try NSDictionary(contentsOf: package.appending(path: "Info.plist"), error: ())
        let localizations = try XCTUnwrap(info["CFBundleLocalizations"] as? [String])
        for preferred in [["zh-Hans-CN"], ["zh-Hans-US", "en-US"], ["zh-Hant-TW"], ["zh-Hant-TW", "zh-Hans-CN"],
                          ["ar-EG"], ["en-GB"], ["fr-FR", "ar-SA"], ["fr-FR"], ["pt-BR", "zh-Hans"]] {
            let picked = Bundle.preferredLocalizations(from: localizations, forPreferences: preferred).first
            let engine = PickerWords.negotiate(preferred)
            XCTAssertEqual(picked, engine == .enUS ? "en" : engine.rawValue, "\(preferred)")
        }
    }

    func testNumbersAndDatesFollowTheInterfaceLanguageWithLatinDigits() {
        // Arabic for someone in Egypt: Arabic month names, but Latin digits.
        let arabic = PickerWords.interfaceLocale(.ar, region: Locale.Region("EG"))
        XCTAssertEqual(1234.formatted(.number.locale(arabic).grouping(.never)), "1234")
        let day = Date(timeIntervalSince1970: 1_767_225_600) // 1 January 2026
        let written = day.formatted(Date.FormatStyle(date: .long, time: .omitted, timeZone: .gmt).locale(arabic))
        XCTAssertTrue(written.contains("2026") && written.contains("يناير"), written)
        // Chinese for someone in the United States: Chinese words, the person's region kept.
        let chinese = PickerWords.interfaceLocale(.zhHans, region: Locale.Region("US"))
        XCTAssertEqual(chinese.region, Locale.Region("US"))
        let chineseDay = day.formatted(Date.FormatStyle(date: .long, time: .omitted, timeZone: .gmt).locale(chinese))
        XCTAssertEqual(chineseDay, "2026年1月1日")
    }

    private func answer(_ preferred: String, capacity: Int) -> String? {
        var bytes = [UInt8](repeating: 0, count: capacity)
        let length = withUtf8(preferred) { ibis_native_language($0, &bytes, bytes.count) }
        return length == 0 ? nil : String(decoding: bytes.prefix(length), as: UTF8.self)
    }
}
