import AppKit
import CIbisNative

/// Local crash capture. macOS writes its own report when Ibis crashes, and the
/// daemon leaves a small one when it panics. At launch Ibis looks for a report
/// newer than the last it knew of and offers to copy it, so the person can paste
/// it into an issue. Nothing is read beyond its name and date until the person
/// asks, and nothing is ever sent (decision 0008).
struct CrashReport: Equatable {
    let url: URL
    let date: Date
}

enum CrashReports {
    private static let seenKey = "lastCrashReportSeen"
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

    /// A new report since the last launch, remembered so it is offered once. The
    /// first launch only records the time: reports from before Ibis knew of them are not news.
    static func fresh(defaults: PreferenceStore = UserDefaults.standard, folders: [URL] = folders,
                      now: Date = .now) -> CrashReport? {
        let seen = defaults.dictionary(forKey: seenKey)?["date"] as? Date
        let report = seen.flatMap { newest(after: $0, in: folders) }
        defaults.set(["date": report?.date ?? now], forKey: seenKey)
        return report
    }

    /// The report's text for the clipboard, bounded.
    static func text(of report: CrashReport) -> String? {
        guard let handle = try? FileHandle(forReadingFrom: report.url) else { return nil }
        defer { try? handle.close() }
        guard let data = try? handle.read(upToCount: copyLimit) else { return nil }
        return String(decoding: data, as: UTF8.self)
    }

    /// Offer a new report once: Copy Crash Report puts it on the clipboard.
    @MainActor static func offerNew() {
        guard let report = fresh() else { return }
        let alert = NSAlert()
        alert.messageText = SettingsDeclaration.text("settings-crash-title")
        alert.informativeText = SettingsDeclaration.text(
            "settings-crash-line", report.date.formatted(date: .abbreviated, time: .shortened))
        alert.addButton(withTitle: SettingsDeclaration.text("settings-crash-copy"))
        alert.addButton(withTitle: SettingsDeclaration.text("settings-crash-dismiss"))
        guard alert.runModal() == .alertFirstButtonReturn, let text = text(of: report) else { return }
        _ = withUtf8(text) { ibis_native_copy_text($0) }
    }
}
