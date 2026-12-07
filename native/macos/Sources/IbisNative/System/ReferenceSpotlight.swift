import CoreSpotlight
import Foundation
import UniformTypeIdentifiers

@MainActor
final class ReferenceSpotlight {
    private static let domain = "ibis.library-references"
    private let index = CSSearchableIndex(name: domain)
    private var published: Fingerprint?
    private var reconciled = false
    private var syncing = false
    private var superseded = false

    static func isReferenceID(_ id: String) -> Bool {
        let hash = id.utf8.dropFirst(3)
        return id.hasPrefix("id:") && hash.count == 64 && hash.allSatisfy { (48...57).contains($0) || (97...102).contains($0) }
    }

    static func item(_ reference: SpotlightReference) -> CSSearchableItem {
        let attributes = CSSearchableItemAttributeSet(contentType: .item)
        attributes.title = reference.title
        let item = CSSearchableItem(uniqueIdentifier: reference.id, domainIdentifier: domain, attributeSet: attributes)
        item.expirationDate = .distantFuture
        return item
    }

    func refresh(using actions: MacSystemActions, settingsChanged: Bool = false) {
        // Review builds and disposable profiles share the app's bundle id.
        // Their settings must never replace the installed app's system index.
        guard ProcessInfo.processInfo.environment["IBIS_CONFIG_DIR"] == nil,
              ReviewState.requested == nil, CSSearchableIndex.isIndexingAvailable()
        else { return }
        if syncing {
            if settingsChanged { superseded = true }
            return
        }
        syncing = true
        Task {
            defer { syncing = false }
            repeat {
                superseded = false
                do { try await sync(using: actions) }
                catch {
                    published = nil
                    reconciled = false
                    try? await index.deleteSearchableItems(withDomainIdentifiers: [Self.domain])
                    if settingsChanged { NoticeHUD.shared.show(pickerError(error)) }
                }
            } while superseded
        }
    }

    private func sync(using actions: MacSystemActions) async throws {
        var page = try await page(using: actions, offset: 0, revision: published)
        guard !superseded, !reconciled || page.revision != published else { return }
        reconciled = false
        published = nil
        try await index.deleteSearchableItems(withDomainIdentifiers: [Self.domain])
        let revision = page.revision
        while !superseded {
            if !page.entries.isEmpty { try await index.indexSearchableItems(page.entries.map(Self.item)) }
            guard let next = page.next else {
                published = revision
                reconciled = true
                return
            }
            page = try await self.page(using: actions, offset: next, revision: revision)
            guard page.revision == revision else { throw DaemonError.changed }
        }
    }

    private func page(using actions: MacSystemActions, offset: UInt64, revision: Fingerprint?) async throws -> SpotlightPage {
        guard case let .spotlightPage(page) = try await actions.call(.spotlightPage(offset: offset, revision: revision)) else {
            throw DaemonError.invalidFrame
        }
        return page
    }
}
