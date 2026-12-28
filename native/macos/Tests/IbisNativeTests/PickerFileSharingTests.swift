import AppKit
import UniformTypeIdentifiers
import XCTest
@testable import IbisNative

final class PickerFileSharingTests: XCTestCase {
    @MainActor
    func testRowFileActionsUseTheResolvedLocalFile() async throws {
        let fixture = try Fixture()
        let pdf = fixture.root.appendingPathComponent("Invented atlas.pdf")
        var page = CGRect(x: 0, y: 0, width: 200, height: 200)
        let context = try XCTUnwrap(CGContext(pdf as CFURL, mediaBox: &page, nil))
        context.beginPDFPage(nil)
        context.endPDFPage()
        context.closePDF()
        let library = fixture.root.appendingPathComponent("Invented Atlas.bib")
        try """
        @book{atlas, title={Invented Atlas}, author={Lee, Ada}, year={2026},
          file={Invented atlas:Invented atlas.pdf:application/pdf}
        }
        @book{lanterns, title={Invented Lanterns}, author={Vale, Mira}, year={2024}}
        """.write(to: library, atomically: true, encoding: .utf8)
        try fixture.identifyDaemon()
        let picker = PickerStore(engine: fixture.client(), file: library, writeCitation: { _ in 0 })
        picker.present(app: nil)
        defer { picker.dismiss() }
        try await eventually { picker.libraryReady }
        picker.type("invented")
        try await eventually { picker.settled && picker.rows.count == 2 }
        let atlas = try XCTUnwrap(picker.rows.first(where: { $0.citationKey == "atlas" })?.id)
        let lanterns = try XCTUnwrap(picker.rows.first(where: { $0.citationKey == "lanterns" })?.id)
        let fileLabels = [PickerWords.text(.copyFile), PickerWords.text(.windowShare)]
        XCTAssertTrue(picker.offersReferenceFile(atlas))
        XCTAssertFalse(picker.offersReferenceFile(lanterns))
        XCTAssertEqual(picker.referenceMenu(for: atlas).flatMap(\.actions).map(\.label).filter(fileLabels.contains), fileLabels)
        XCTAssertTrue(picker.referenceMenu(for: lanterns).flatMap(\.actions).allSatisfy { !fileLabels.contains($0.label) })
        XCTAssertTrue(picker.referenceFileDrag(lanterns).registeredTypeIdentifiers.isEmpty)

        picker.highlight(atlas)
        try await eventually { picker.settled && picker.screen?.rowMenuTarget == atlas }
        let menu = picker.nativeReferenceMenu(for: atlas)
        let groups = picker.referenceMenu(for: atlas)
        XCTAssertEqual(menu.items.filter(\.isSectionHeader).map(\.title), groups.compactMap(\.label))
        XCTAssertFalse(menu.items.filter(\.isSectionHeader).isEmpty)
        let peek = try XCTUnwrap(picker.action(.peek))
        let key = try XCTUnwrap(picker.key(for: .peek))
        let entry = try XCTUnwrap(menu.item(withTitle: peek.label))
        XCTAssertEqual(entry.keyEquivalent, key.key)
        XCTAssertEqual(entry.keyEquivalentModifierMask, key.modifiers)
        XCTAssertNil(picker.referenceMenu(for: lanterns).flatMap(\.actions).first { $0.label == peek.label }?.binding)

        let resolved = try await picker.referenceFile(atlas)
        XCTAssertEqual(resolved.standardizedFileURL, pdf.standardizedFileURL)
        let pasteboard = NSPasteboard.withUniqueName()
        defer { pasteboard.releaseGlobally() }
        XCTAssertTrue(FileSharingPicker.copy(resolved, to: pasteboard))
        let copied = pasteboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL]
        XCTAssertEqual(copied?.map(\.standardizedFileURL), [pdf.standardizedFileURL])

        let drag = picker.referenceFileDrag(atlas)
        XCTAssertTrue(drag.hasItemConformingToTypeIdentifier(UTType.pdf.identifier))
        XCTAssertFalse(drag.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier))
        let data: Data = try await withCheckedThrowingContinuation { continuation in
            drag.loadFileRepresentation(forTypeIdentifier: UTType.pdf.identifier) { url, error in
                do {
                    guard let url else { throw error ?? CocoaError(.fileReadUnknown) }
                    XCTAssertNotEqual(url.standardizedFileURL, pdf.standardizedFileURL)
                    continuation.resume(returning: try Data(contentsOf: url))
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }
        XCTAssertEqual(data, try Data(contentsOf: pdf))
    }
}
