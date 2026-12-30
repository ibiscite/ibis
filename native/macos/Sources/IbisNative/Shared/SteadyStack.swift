import SwiftUI

/// A scrolling list's rows. Where scroll bars always show, a lazy list that only
/// just overflows can add and remove its bar without end while the pointer rests
/// on it. A short list is plain; a long one always needs its bar and stays lazy.
struct SteadyStack<Content: View>: View {
    static var short: Int { 60 }

    let count: Int
    let spacing: CGFloat
    @ViewBuilder let content: () -> Content

    var body: some View {
        if count <= Self.short {
            VStack(alignment: .leading, spacing: spacing, content: content)
        } else {
            LazyVStack(alignment: .leading, spacing: spacing, content: content)
        }
    }
}
