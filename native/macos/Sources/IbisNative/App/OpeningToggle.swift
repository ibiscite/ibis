import CIbisNative

/// The CLI waits for the app to answer a file-open receipt.
struct OpeningToggle {
    private let receipt: OpaquePointer
    let writerToken: String?

    init?(file: String) {
        guard let receipt = file.withCString({ ibis_native_open_toggle($0) }) else { return nil }
        self.receipt = receipt
        // The native receipt validator checked the complete file name.
        let parts = file.split(separator: "/").last?.split(separator: "-") ?? []
        writerToken = parts.count == 5 && parts[3] == "writer" ? String(parts[4]) : nil
    }

    func answer(when canToggle: @autoclosure () -> Bool, toggle: () -> Void) -> Bool {
        let toggled = ibis_native_toggle_is_current(receipt) && canToggle()
        if toggled { toggle() }
        return ibis_native_answer_toggle(receipt, toggled)
    }
}
