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

        let resolved = try await picker.referenceFile(atlas)
        XCTAssertEqual(resolved.standardizedFileURL, pdf.standardizedFileURL)
        let pasteboard = NSPasteboard.withUniqueName()
        defer { pasteboard.releaseGlobally() }
        XCTAssertTrue(FileSharingPicker.copy(resolved, to: pasteboard))
        let copied = pasteboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL]
        XCTAssertEqual(copied?.map(\.standardizedFileURL), [pdf.standardizedFileURL])

        let drag = picker.referenceFileDrag(atlas)
        XCTAssertTrue(drag.hasItemConformingToTypeIdentifier(UTType.pdf.identifier))
        let data: Data = try await withCheckedThrowingContinuation { continuation in
            drag.loadDataRepresentation(forTypeIdentifier: UTType.fileURL.identifier) { data, error in
                if let data { continuation.resume(returning: data) }
                else { continuation.resume(throwing: error ?? CocoaError(.fileReadUnknown)) }
            }
        }
        let dragged = URL(dataRepresentation: data, relativeTo: nil)
        XCTAssertEqual(dragged?.standardizedFileURL, pdf.standardizedFileURL)
    }
}
