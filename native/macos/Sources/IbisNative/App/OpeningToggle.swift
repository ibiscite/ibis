import CIbisNative

/// The CLI waits for the app to answer a file-open receipt.
struct OpeningToggle {
    private let receipt: OpaquePointer

    init?(file: String) {
        guard let receipt = file.withCString({ ibis_native_open_toggle($0) }) else { return nil }
        self.receipt = receipt
    }

    func answer(when canToggle: @autoclosure () -> Bool, toggle: () -> Void) -> Bool {
        let toggled = ibis_native_toggle_is_current(receipt) && canToggle()
        if toggled { toggle() }
        return ibis_native_answer_toggle(receipt, toggled)
    }
}
