import Foundation
import XCTest
@testable import IbisNative

final class CrashReportsTests: XCTestCase {
    private func folder(_ files: [(String, Date)]) throws -> URL {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("crash-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: url) }
        for (name, date) in files {
            let file = url.appendingPathComponent(name)
            try Data("report".utf8).write(to: file)
            try FileManager.default.setAttributes([.modificationDate: date], ofItemAtPath: file.path)
        }
        return url
    }

    func testOnlyIbisReportsAreRecognised() {
        for name in ["IbisNative-2026-12-07-100000.ips", "ibis-2026-12-07-100000.crash", "panic-000000000001-4.txt"] {
            XCTAssertTrue(CrashReports.isIbis(name), name)
        }
        for name in ["Safari-2026-12-07.ips", "IbisNative.txt", "notes.txt", "panic-1.ips"] {
            XCTAssertFalse(CrashReports.isIbis(name), name)
        }
    }

    func testFirstLaunchOffersNothingAndANewReportOutlastsLaunchesUntilAnswered() throws {
        let start = Date(timeIntervalSince1970: 1_000_000)
        let folder = try folder([("IbisNative-old.ips", start.addingTimeInterval(-60))])
        let defaults = MemoryPreferences()
        XCTAssertNil(CrashReports.latest(defaults: defaults, folders: [folder], now: start))
        try Data("new".utf8).write(to: folder.appendingPathComponent("IbisNative-new.ips"))
        try FileManager.default.setAttributes([.modificationDate: start.addingTimeInterval(30)],
                                              ofItemAtPath: folder.appendingPathComponent("IbisNative-new.ips").path)
        // Opened at login and quit before the picker ever showed it: the next launch still finds it.
        for launch in [60.0, 120] {
            let report = try XCTUnwrap(CrashReports.latest(defaults: defaults, folders: [folder],
                                                           now: start.addingTimeInterval(launch)))
            XCTAssertEqual(report.url.lastPathComponent, "IbisNative-new.ips")
            XCTAssertEqual(report.written, 1_000_030, "the engine knows a report by when it was written")
            XCTAssertEqual(CrashReports.text(of: report), "new")
        }
    }
}
