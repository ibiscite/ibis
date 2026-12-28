import CIbisNative
import Foundation

/// The Rust library's paste calls, answered in the contract's own words.
enum NativeDelivery {
    /// What Return would do now: `.pasteSent` when a paste can be offered.
    static func decision(expected pid: Int32, enabled: Bool) -> DeliveryEffect {
        read { ibis_native_paste_decision(pid, enabled, $0, $1) } ?? .copied(reason: .pasteUnavailable)
    }

    static func paste(_ receipt: UInt32, _ peer: UnsafeMutableRawPointer?,
                      _ peerOpen: (@convention(c) (UnsafeMutableRawPointer?) -> Bool)?) -> DeliveryEffect {
        // An unread answer may follow a sent paste, so never call it a copy.
        read { ibis_native_paste(receipt, peer, peerOpen, $0, $1) } ?? .unknown(uncertainty: .noAnswer)
    }

    private static func read(_ call: (UnsafeMutablePointer<UInt8>?, Int) -> Int) -> DeliveryEffect? {
        var bytes = [UInt8](repeating: 0, count: 256)
        let length = bytes.withUnsafeMutableBufferPointer { call($0.baseAddress, $0.count) }
        return try? JSONDecoder().decode(DeliveryEffect.self, from: Data(bytes.prefix(length)))
    }
}

extension DeliveryEffect {
    /// Why this was a copy, when there is a reason.
    var copyReason: CopyReason? {
        if case let .copied(reason) = self { reason } else { nil }
    }
}
