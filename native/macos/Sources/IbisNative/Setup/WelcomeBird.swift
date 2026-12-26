import SwiftUI

/// The bird at the head of the introduction. It draws itself once, as the brand's
/// animated mark does, and dips its beak as a citation lands on the sheet below.
struct WelcomeBird: View {
    let size: CGFloat
    /// Draw the bird from nothing the first time it appears.
    let draws: Bool
    /// Each new value is one dip.
    let dips: Int
    @State private var neck = 0.0
    @State private var crown = false
    @State private var finished = false
    @Environment(\.colorScheme) private var scheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private var still: Bool { reduceMotion || !draws }

    /// The mark's own clear space is a tenth of its size on each side.
    private var side: CGFloat { size / 0.8 }

    var body: some View {
        ZStack {
            if !still {
                ZStack {
                    BirdNeck().trim(from: 0, to: neck)
                        .stroke(ink, style: StrokeStyle(lineWidth: 8.5 * side / BirdSpace.side, lineCap: .round))
                    BirdCrown().fill(ink)
                        .scaleEffect(crown ? 1 : 0.08, anchor: BirdSpace.crown)
                        .rotationEffect(.degrees(crown ? 0 : -28), anchor: BirdSpace.crown)
                        .opacity(crown ? 1 : 0)
                }
                .opacity(finished ? 0 : 1)
            }
            MacBrandMark(size: side).opacity(still || finished ? 1 : 0)
        }
        .frame(width: side, height: side)
        .keyframeAnimator(initialValue: 0.0, trigger: reduceMotion ? 0 : dips) { bird, angle in
            bird.rotationEffect(.degrees(angle), anchor: BirdSpace.foot)
        } keyframes: { _ in
            KeyframeTrack {
                CubicKeyframe(16, duration: 0.18)
                SpringKeyframe(0, duration: 0.5, spring: .bouncy)
            }
        }
        .frame(height: size)
        .accessibilityHidden(true)
        .onAppear {
            guard !still, !finished else { return }
            withAnimation(.timingCurve(0.2, 0.8, 0.2, 1, duration: 0.55).delay(0.1)) { neck = 1 }
            withAnimation(.spring(duration: 0.5, bounce: 0.25).delay(0.45)) { crown = true }
            withAnimation(.linear(duration: 0.2).delay(1)) { finished = true }
        }
    }

    private var ink: LinearGradient {
        let colors = scheme == .dark
            ? [Color(red: 1, green: 127 / 255, blue: 94 / 255), .ibisScarletOnDark]
            : [Color(red: 207 / 255, green: 70 / 255, blue: 40 / 255), Color(red: 181 / 255, green: 51 / 255, blue: 26 / 255)]
        return LinearGradient(colors: colors, startPoint: .top, endPoint: .bottom)
    }
}

/// The drawing space of brand/exports/ibis-mark.svg.
private enum BirdSpace {
    static let side: CGFloat = 85.1478
    static let foot = unit(36, 80)
    static let crown = unit(39.5, 29.2)

    static func point(_ x: CGFloat, _ y: CGFloat, in rect: CGRect) -> CGPoint {
        let unit = unit(x, y)
        return CGPoint(x: rect.minX + unit.x * rect.width, y: rect.minY + unit.y * rect.height)
    }

    private static func unit(_ x: CGFloat, _ y: CGFloat) -> UnitPoint {
        UnitPoint(x: (x - 8.951) / side, y: (y - 12.69) / side)
    }
}

private struct BirdNeck: Shape {
    func path(in rect: CGRect) -> Path {
        func at(_ x: CGFloat, _ y: CGFloat) -> CGPoint { BirdSpace.point(x, y, in: rect) }
        return Path { path in
            path.move(to: at(36, 80))
            path.addCurve(to: at(32, 52), control1: at(35, 70), control2: at(30, 62))
            path.addCurve(to: at(41, 38), control1: at(33.5, 45), control2: at(36.5, 40.5))
        }
    }
}

private struct BirdCrown: Shape {
    func path(in rect: CGRect) -> Path {
        func at(_ x: CGFloat, _ y: CGFloat) -> CGPoint { BirdSpace.point(x, y, in: rect) }
        let head = at(31.5, 25)
        return Path { path in
            path.move(to: at(41, 25))
            path.addCurve(to: at(84.5, 69), control1: at(62, 25.5), control2: at(77, 39))
            path.addCurve(to: at(43, 43.2), control1: at(75, 50), control2: at(63, 41.5))
            path.closeSubpath()
            path.addEllipse(in: CGRect(origin: head, size: CGSize(width: at(50.5, 25).x - head.x, height: at(41, 44).y - head.y)))
        }
    }
}
