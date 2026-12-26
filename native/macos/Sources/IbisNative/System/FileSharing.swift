import AppKit

@MainActor
final class FileSharingPicker: NSObject, NSSharingServicePickerDelegate, NSSharingServiceDelegate {
    private var picker: NSSharingServicePicker?
    private var failure: (() -> Void)?

    func show(_ file: URL, relativeTo rect: CGRect, of view: NSView, onFailure: (() -> Void)? = nil) {
        if let onFailure, NSSharingService.sharingServices(forItems: [file]).isEmpty {
            onFailure()
            return
        }
        let picker = NSSharingServicePicker(items: [file])
        picker.delegate = self
        failure = onFailure
        self.picker = picker
        picker.show(relativeTo: rect, of: view, preferredEdge: .minY)
    }

    func sharingServicePicker(
        _ sharingServicePicker: NSSharingServicePicker, delegateFor sharingService: NSSharingService
    ) -> (any NSSharingServiceDelegate)? { self }

    func sharingService(_ sharingService: NSSharingService, didFailToShareItems items: [Any], error: any Error) {
        let failure = self.failure
        self.failure = nil
        let cocoa = error as NSError
        if cocoa.domain != NSCocoaErrorDomain || cocoa.code != NSUserCancelledError { failure?() }
    }

    func sharingService(_ sharingService: NSSharingService, didShareItems items: [Any]) {
        failure = nil
    }

    static func copy(_ file: URL, to pasteboard: NSPasteboard = .general) -> Bool {
        pasteboard.clearContents()
        return pasteboard.writeObjects([file as NSURL])
    }
}
