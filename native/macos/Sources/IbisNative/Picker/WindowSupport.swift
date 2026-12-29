import AppKit
import CIbisNative

extension PickerRow {
    var isReference: Bool { command == nil && citation == nil }
}


func pickerError(_ error: Error) -> String {
    (error as? LinkError)?.errorDescription
        ?? (error as? EngineClient.Rejected)?.data.text
        ?? PickerWords.text(.requestFailed)
}

/// Rust borrows this buffer only while body runs.
func withUtf8<T>(_ text: String?, _ body: (IbisUtf8) -> T) -> T {
    guard let text else { return body(IbisUtf8(data: nil, len: 0)) }
    return Array(text.utf8).withUnsafeBufferPointer { bytes in
        body(IbisUtf8(data: bytes.baseAddress, len: bytes.count))
    }
}

