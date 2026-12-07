import AppKit
import Carbon
import CoreSpotlight

/// External text can only open and fill the picker. It cannot deliver a
/// citation, change its destination or open a path.
struct SystemPickerLink {
    let query: String

    init?(_ url: URL) {
        guard let parts = URLComponents(url: url, resolvingAgainstBaseURL: false),
              parts.scheme?.lowercased() == "ibis", parts.host?.lowercased() == "cite",
              parts.path.isEmpty, parts.user == nil, parts.password == nil, parts.port == nil,
              parts.fragment == nil, let items = parts.queryItems, items.count == 1, let item = items.first,
              item.name == "q", let value = item.value, let query = Self.clean(value)
        else { return nil }
        self.query = query
    }

    static func clean(_ text: String) -> String? {
        let query = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty, query.utf8.count <= 16 * 1024,
              query.unicodeScalars.allSatisfy({
                  !CharacterSet.controlCharacters.contains($0) || ["\n", "\r", "\t"].contains($0)
              })
        else { return nil }
        return query
    }
}

@MainActor
final class SystemIngress: NSObject {
    private let actions: MacSystemActions

    init(actions: MacSystemActions) { self.actions = actions }

    func registerURLHandler() {
        NSAppleEventManager.shared().setEventHandler(self, andSelector: #selector(openURL(_:reply:)),
            forEventClass: AEEventClass(kInternetEventClass), andEventID: AEEventID(kAEGetURL))
    }

    @objc private func openURL(_ event: NSAppleEventDescriptor, reply: NSAppleEventDescriptor) {
        guard let value = event.paramDescriptor(forKeyword: keyDirectObject)?.stringValue,
              let url = URL(string: value), let link = SystemPickerLink(url) else { return }
        try? actions.present(.picker(link.query))
    }

    @objc(citeWithIbis:userData:error:)
    func cite(_ board: NSPasteboard, userData: String?, error: AutoreleasingUnsafeMutablePointer<NSString?>) {
        guard let selection = board.string(forType: .string), let query = SystemPickerLink.clean(selection) else {
            error.pointee = String(localized: "Select a short passage to search for references.") as NSString
            return
        }
        do { try actions.present(.picker(query)) }
        catch let failure { error.pointee = failure.localizedDescription as NSString }
    }

    @objc(lookUpDoiWithIbis:userData:error:)
    func lookUpDoi(_ board: NSPasteboard, userData: String?, error: AutoreleasingUnsafeMutablePointer<NSString?>) {
        guard let selection = board.string(forType: .string), let query = SystemPickerLink.clean(selection) else {
            error.pointee = String(localized: "Select one DOI to look up.") as NSString
            return
        }
        // Decode an identifier locally, then let the picker offer its usual
        // online action if the identifier is missing.
        Task {
            do {
                let doi = try await actions.text(.doiQuery(selection: query))
                try actions.present(.picker(doi))
            } catch { NoticeHUD.shared.show(pickerError(error)) }
        }
    }

    func continueReference(_ activity: NSUserActivity) -> Bool {
        guard activity.activityType == CSSearchableItemActionType,
              let id = activity.userInfo?[CSSearchableItemActivityIdentifier] as? String,
              ReferenceSpotlight.isReferenceID(id) else { return false }
        Task {
            do {
                let query = try await actions.text(.spotlightOpen(id: id))
                try actions.present(.picker(query))
            } catch { NoticeHUD.shared.show(pickerError(error)) }
        }
        return true
    }
}
