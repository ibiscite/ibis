import AppKit
import CIbisNative
import Foundation

/// Local crash capture. macOS writes its own report when Ibis crashes, and the
/// daemon leaves a small one when it panics. At launch Ibis looks for the newest
/// report since it first ran, and the picker offers to copy it, so the person can
/// paste it into an issue. The engine remembers which report was answered, so each
/// is offered until it is copied or dismissed. Nothing is read beyond its name and
/// date until the person asks, and nothing is ever sent.
struct CrashReport: Equatable {
    let url: URL
    let date: Date

    /// When it was written, in whole seconds since 1970: the engine's name for it.
    var written: UInt64 { UInt64(max(0, date.timeIntervalSince1970)) }
}

enum CrashReports {
    private static let sinceKey = "crashReportsSince"
    /// A copied report is cut at this size.
    static let copyLimit = 2 * 1_024 * 1_024

    /// Where reports are written: macOS's own, and the daemon's beside the stable profile.
    static var folders: [URL] {
        let library = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library")
        return [library.appendingPathComponent("Logs/DiagnosticReports"),
                library.appendingPathComponent("Application Support/com.ibiscite.ibis/crash")]
    }

    /// Whether a file in these folders is Ibis's: the app's or the command's crash report, or a daemon panic.
    static func isIbis(_ name: String) -> Bool {
        let report = name.hasSuffix(".ips") || name.hasSuffix(".crash")
        return (report && (name.hasPrefix("IbisNative-") || name.hasPrefix("ibis-")))
            || (name.hasPrefix("panic-") && name.hasSuffix(".txt"))
    }

    /// The newest Ibis report after `seen`, or nil.
    static func newest(after seen: Date, in folders: [URL], fileManager: FileManager = .default) -> CrashReport? {
        var found: CrashReport?
        for folder in folders {
            let urls = (try? fileManager.contentsOfDirectory(
                at: folder, includingPropertiesForKeys: [.contentModificationDateKey])) ?? []
            for url in urls where isIbis(url.lastPathComponent) {
                guard let date = try? url.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate,
                      date > seen, date > (found?.date ?? .distantPast) else { continue }
                found = CrashReport(url: url, date: date)
            }
        }
        return found
    }

    /// The newest report since Ibis first ran, for the picker to offer. The first
    /// launch only records the time: reports from before Ibis knew of them are not
    /// news. Finding one consumes nothing; the engine keeps which one was answered.
    static func latest(defaults: PreferenceStore = OwnPreferences.store, folders: [URL] = folders,
                       now: Date = .now) -> CrashReport? {
        guard let since = defaults.dictionary(forKey: sinceKey)?["date"] as? Date else {
            defaults.set(["date": now], forKey: sinceKey)
            return nil
        }
        return newest(after: since, in: folders)
    }

    /// The report's text for the clipboard, bounded.
    static func text(of report: CrashReport) -> String? {
        guard let handle = try? FileHandle(forReadingFrom: report.url) else { return nil }
        defer { try? handle.close() }
        guard let data = try? handle.read(upToCount: copyLimit) else { return nil }
        return String(decoding: data, as: UTF8.self)
    }

    /// Put the report on the clipboard: false if it could not be read or copied.
    @MainActor static func copy(_ report: CrashReport, guardCount: UInt64?) -> Bool {
        guard guardCount == UInt64(NSPasteboard.general.changeCount),
              let values = try? report.url.resourceValues(forKeys: [.contentModificationDateKey, .isRegularFileKey, .isSymbolicLinkKey]),
              values.isRegularFile == true, values.isSymbolicLink != true, values.contentModificationDate == report.date,
              let text = text(of: report), guardCount == UInt64(NSPasteboard.general.changeCount) else { return false }
        return withUtf8(text) { ibis_native_copy_text($0) }
    }
}
