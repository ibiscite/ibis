import SwiftUI

/// The floating controls and the paper they sit over have different edges.
enum WelcomeLayout {
    static let paperMargin: CGFloat = 40
    static let paperTop: CGFloat = 26
    static let paperRadius: CGFloat = 26
    static let thumbnailRadius: CGFloat = 22
    static let barBottom: CGFloat = 26
    static let barClearance: CGFloat = 110
    static let barGap: CGFloat = 14
    static let barInset: CGFloat = 7
    static let buttonInset: CGFloat = 18
    static let dockInset: CGFloat = 6
    static let dockItemRadius: CGFloat = 20
    static let dockRadius = dockItemRadius + dockInset
    static let titleTop: CGFloat = 34
    static let wordGap: CGFloat = 6
    static let keyInset: CGFloat = 2
}

/// The introduction's opening: a shelf of papers, one key, and the same paper landing in the
/// shape each place needs. Everything is a function of the time, so it can stop and go anywhere.
struct WelcomeStage: View {
    static var pages: [OnboardingPlace] { SettingsDeclaration.onboarding.places }
    private static var words: OnboardingOpening { SettingsDeclaration.onboarding.opening }
    static let press = 5.2
    static let end = 13.8
    private static let firstLanding = press + 3.2
    private static let step = 1.2

    let time: Double
    let shortcut: String
    let hovered: OnboardingPlaceId?
    /// The page the dock points at comes to the middle.
    let focus: OnboardingPlaceId?
    let firstSample: Bool
    @State private var sampleLanded = false
    let choose: (OnboardingPlace) -> Void
    let hover: (OnboardingPlaceId?) -> Void
    /// Where each page holds its citation, from the middle of the page.
    @State private var slots: [OnboardingPlaceId: CGPoint] = [:]
    @Environment(\.colorScheme) private var scheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        GeometryReader { proxy in
            let size = proxy.size
            ZStack {
                bird(size)
                if time < Self.press + 2.35 { shelf(size).accessibilityHidden(true) }
                strip(size)
                headline(size)
                if time < departs(4) { flyer(size).accessibilityHidden(true) }
                if time < Self.press + 0.5 { keycap(size) }
            }
            .frame(width: size.width, height: size.height)
            .onAppear {
                // Only the ink changes. The sentence and choices are usable from the first frame.
                withAnimation(firstSample && !reduceMotion ? .easeOut(duration: 0.36).delay(0.16) : nil) {
                    sampleLanded = true
                }
            }
        }
    }

    // MARK: Time

    private func out(_ from: Double, _ to: Double) -> Double {
        let x = min(1, max(0, (time - from) / (to - from)))
        return 1 - pow(1 - x, 3)
    }

    private func both(_ from: Double, _ to: Double) -> Double {
        let x = min(1, max(0, (time - from) / (to - from)))
        return x < 0.5 ? 4 * x * x * x : 1 - pow(-2 * x + 2, 3) / 2
    }

    private func mix(_ a: CGFloat, _ b: CGFloat, _ x: Double) -> CGFloat { a + (b - a) * x }

    private func departs(_ stop: Int) -> Double { Self.firstLanding + 0.75 + Double(stop - 1) * Self.step }
    private func lands(_ stop: Int) -> Double { stop == 0 ? Self.firstLanding : departs(stop) + 0.72 }
    private var overview: Double { both(departs(4), departs(4) + 0.95) }

    /// The page in the middle of the window.
    private var middle: Double {
        let travelled = (1...3).reduce(1.0) { $0 + both(departs($1), departs($1) + 0.62) }
        let rest = focus.flatMap { id in Self.pages.firstIndex { $0.id == id } }.map(Double.init) ?? 1.5
        return travelled + (rest - travelled) * overview
    }

    // MARK: The shelf

    private func shelf(_ size: CGSize) -> some View {
        let gone = both(Self.press + 0.15, Self.press + 1.0)
        return ForEach(Array(zip(Self.words.shelf, StagePlace.all).enumerated()), id: \.offset) { index, shown in
            let (paper, place) = shown
            let enters = out(2.5 + Double(index) * 0.07, 3.7 + Double(index) * 0.07)
            let drift = CGSize(width: sin(time * 0.5 + Double(index)) * 5 * place.depth,
                               height: cos(time * 0.42 + Double(index) * 1.7) * 6 * place.depth)
            let away = CGPoint(x: place.x - 0.5, y: place.y - 0.5)
            if paper.chosen {
                let front = out(Self.press + 0.1, Self.press + 0.9)
                let folds = both(Self.press + 1.75, Self.press + 2.35)
                StagePage(paper: paper)
                    .scaleEffect(mix(mix(place.depth, 1.5, front), 0.12, folds))
                    .rotationEffect(.degrees(place.turn * (1 - front)))
                    .blur(radius: folds * 5)
                    .opacity(enters * (1 - both(Self.press + 2.05, Self.press + 2.35)))
                    .position(x: mix(place.x * size.width, size.width / 2, front) + drift.width * (1 - front),
                              y: mix(place.y * size.height, size.height * 0.56, front) + (1 - enters) * 160 + drift.height * (1 - front))
                    .zIndex(2)
            } else {
                StagePage(paper: paper)
                    .scaleEffect(place.depth * (1 + gone * 0.7))
                    .rotationEffect(.degrees(place.turn))
                    .blur(radius: (1 - place.depth) * 4 + gone * 14)
                    .opacity(enters * (1 - gone))
                    .position(x: (place.x + away.x * gone * 0.6) * size.width + drift.width,
                              y: (place.y + away.y * gone * 0.6) * size.height + drift.height + (1 - enters) * 160)
            }
        }
    }

    private func bird(_ size: CGSize) -> some View {
        let top = both(Self.press + 0.2, Self.press + 1.1)
        return WelcomeBird(size: 112, draws: time < Self.end, dips: (time > 1.5 ? 1 : 0) + (time > Self.firstLanding - 0.1 ? 1 : 0))
            .scaleEffect(mix(1, 0.5, top))
            .position(x: size.width / 2, y: mix(size.height * 0.36, 62, top))
    }

    // MARK: The words

    private func headline(_ size: CGSize) -> some View {
        let top = both(Self.press + 0.2, Self.press + 1.1)
        let second = Self.press + 2.7
        let stop = Text(verbatim: ".")
            .foregroundStyle((scheme == .dark ? Color.ibisScarletOnDark : .ibisScarlet).opacity(out(1.62, 1.7)))
        return ZStack {
            // The bird sets the full stop with its beak.
            Text("\(Text(verbatim: SettingsDeclaration.text(Self.words.idea)))\(stop)")
                .opacity(out(0.5, 1.1) * (1 - out(2.7, 3.0)))
            Text(verbatim: SettingsDeclaration.text(Self.words.kept))
                .opacity(out(3.0, 3.5) * (1 - out(Self.press + 0.02, Self.press + 0.28)))
            Text(verbatim: SettingsDeclaration.text(Self.words.found))
                .opacity(out(Self.press + 0.95, Self.press + 1.3) * (1 - out(Self.press + 1.8, Self.press + 2.1)))
            Text(verbatim: SettingsDeclaration.text(Self.words.everywhere))
                .opacity(out(second, second + 0.5) * (1 - out(departs(4), departs(4) + 0.3)))
            Text(verbatim: SettingsDeclaration.text(Self.words.question))
                .opacity(out(departs(4) + 0.45, departs(4) + 0.9))
        }
        .font(.system(size: mix(38, 28, top), weight: .semibold))
        .lineLimit(1)
        .minimumScaleFactor(0.65)
        .frame(width: size.width * mix(0.8, 0.94, top))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(SettingsDeclaration.text(Self.words.question))
        .accessibilityAddTraits(.isHeader)
        .accessibilityHidden(time < Self.end)
        .position(x: size.width / 2, y: mix(size.height * 0.56, 118, top))
    }

    private func keycap(_ size: CGSize) -> some View {
        let down = out(Self.press - 0.14, Self.press) * (1 - out(Self.press + 0.02, Self.press + 0.3))
        let shows = out(3.7, 4.05) * (1 - out(Self.press + 0.2, Self.press + 0.5))
        return Text(verbatim: shortcut)
            .font(.system(size: 26, weight: .medium, design: .rounded))
            .padding(.horizontal, DesignTokens.gapPage)
            .padding(.vertical, DesignTokens.gapGroup)
            .glassEffect(.regular, in: .rect(cornerRadius: DesignTokens.radiusWindow))
            .scaleEffect(1 - down * 0.09)
            .opacity(shows)
            .position(x: size.width / 2, y: size.height * 0.56 + 78)
    }

    // MARK: The pages

    /// The pages run on under the floating controls.
    private static func pageY(_ size: CGSize) -> CGFloat { 216 + PlacePage.size.height / 2 }
    /// To choose from, the pages stand whole between the question and the dock.
    private static func rest(_ size: CGSize) -> CGFloat {
        max(0, min(0.7, (size.height - 282) / PlacePage.size.height, (size.width - 32) / PlacePage.size.width))
    }
    private static func restY(_ size: CGSize) -> CGFloat { (150 + size.height - 108) / 2 }

    /// Where a place's page lies when the person chooses it, for the page that grows out of it.
    static func frame(of place: OnboardingPlaceId, focus: OnboardingPlaceId?, in size: CGSize) -> CGRect? {
        guard let index = pages.firstIndex(where: { $0.id == place }) else { return nil }
        let middle = focus.flatMap { id in pages.firstIndex { $0.id == id } }.map(Double.init) ?? 1.5
        let away = Double(index) - middle, zoom = rest(size)
        let page = CGSize(width: PlacePage.size.width * zoom, height: PlacePage.size.height * zoom)
        return CGRect(x: size.width / 2 + away * (PlacePage.size.width + 44) * zoom - page.width / 2,
                      y: restY(size) - page.height / 2, width: page.width, height: page.height)
    }

    private func strip(_ size: CGSize) -> some View {
        let enters = both(Self.press + 1.85, Self.press + 2.85)
        let zoom = mix(1, Self.rest(size), overview)
        let pitch = (PlacePage.size.width + 44) * zoom
        return ForEach(Array(Self.pages.enumerated()), id: \.offset) { index, place in
            let away = Double(index) - middle
            let lifted = overview == 1 && hovered == place.id
            PlacePage(place: place, landed: landed(index))
                .onPreferenceChange(CitationSlot.self) { [$slots] in $slots.wrappedValue[place.id] = $0 }
                .scaleEffect(zoom * (1 - min(1, abs(away)) * 0.06 * (1 - overview)) * (lifted ? 1.06 : 1))
                .shadow(color: .black.opacity(scheme == .dark ? 0.4 : 0.14), radius: lifted ? 26 : 16, y: lifted ? 14 : 8)
                .opacity(enters)
                .position(x: size.width / 2 + away * pitch + (1 - enters) * size.width * 0.7,
                          y: mix(Self.pageY(size), Self.restY(size), overview))
                .animation(reduceMotion ? nil : .spring(duration: 0.3), value: lifted)
                .onHover { hover($0 ? place.id : nil) }
                .onTapGesture { choose(place) }
                .allowsHitTesting(overview == 1)
                // The dock below names the same places.
                .accessibilityHidden(true)
        }
    }

    private func landed(_ index: Int) -> Double {
        if firstSample, !reduceMotion, Self.pages[index].id == Self.words.samplePlace {
            return sampleLanded ? 1 : 0
        }
        let stop = index - 1
        guard (0...3).contains(stop) else { return overview }
        return out(lands(stop) - 0.02, lands(stop) + 0.2)
    }

    /// The citation on its way, as glass over the pages.
    private func flyer(_ size: CGSize) -> some View {
        let folded = both(Self.press + 2.0, Self.press + 2.45)
        var stop = 0
        for next in 1...3 where time >= departs(next) { stop = next }
        let from = Self.pages[stop], to = Self.pages[min(stop + 1, 4)]
        let arrives = lands(stop)
        let settles = both(arrives - (stop == 0 ? 0.55 : 0.32), arrives)
        let lifts = stop == 0 ? 1 : out(departs(stop), departs(stop) + 0.2)
        let place = to
        let before = stop == 0 ? nil : from
        let turns = both(departs(max(stop, 1)) + 0.15, departs(max(stop, 1)) + 0.5)
        let visible = folded * (1 - out(arrives, arrives + 0.16)) * (stop == 0 ? 1 : lifts)
        let slot = slots[place.id] ?? .zero, last = before.map { slots[$0.id] ?? .zero } ?? slot
        let x = size.width / 2 + mix(last.x, slot.x, stop == 0 ? 1 : turns) * settles
        let y = mix(180, Self.pageY(size) + slot.y, settles)
        return ZStack {
            if let before { StageCitation(place: before).opacity(max(0, 1 - turns * 2.4)) }
            StageCitation(place: place).opacity(before == nil ? 1 : max(0, turns * 2.4 - 1.4))
        }
        .padding(.horizontal, DesignTokens.gapGroup)
        .padding(.vertical, DesignTokens.gapRelated)
        .glassEffect(.regular, in: .capsule)
        .scaleEffect(mix(mix(0.5, 1.25, folded), 1, settles))
        .opacity(time < departs(4) ? visible : 0)
        .position(x: x, y: y)
    }
}

private struct StageCitation: View {
    let place: OnboardingPlace

    var body: some View {
        Text(verbatim: place.citation)
            .font(place.font)
            .fixedSize()
    }
}

extension OnboardingPlace {
    var holdsKeys: Bool { finished != nil }

    /// The page's own type, which the practice keeps.
    var design: Font.Design {
        switch id {
        case .latex, .markdown: .monospaced
        case .googleDocs, .anywhere: .default
        case .word, .libreOffice: .serif
        }
    }

    var font: Font {
        switch id {
        case .latex, .markdown: .system(size: 17, design: .monospaced)
        case .googleDocs, .anywhere: .system(size: 19)
        case .word, .libreOffice: .system(size: 20, design: .serif)
        }
    }

    @MainActor @ViewBuilder
    func mark(_ side: CGFloat) -> some View {
        WritingPlaceMark(place: writing, width: side).foregroundStyle(Color.primary).drawingGroup().frame(width: side, height: side)
    }
}

/// The middle of the citation, from the middle of its page: where a flying one lands.
private struct CitationSlot: PreferenceKey {
    static let defaultValue = CGPoint.zero
    static func reduce(value: inout CGPoint, nextValue: () -> CGPoint) { value = nextValue() }
}

/// A page that is plainly this kind of place, holding one sentence.
private struct PlacePage: View {
    static let size = CGSize(width: 480, height: 470)
    let place: OnboardingPlace
    /// 0 waits for the citation, 1 holds it.
    let landed: Double
    @Environment(\.colorScheme) private var scheme

    private var night: Bool { place.id == .latex }
    private var left: CGFloat { night ? 66 : 44 }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            PlaceBar(place: place)
            words.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
        .frame(width: Self.size.width, height: Self.size.height)
        .background(PlaceBar.paper(place, scheme))
        .clipShape(.rect(cornerRadius: WelcomeLayout.thumbnailRadius, style: .continuous))
        .overlay { RoundedRectangle(cornerRadius: WelcomeLayout.thumbnailRadius, style: .continuous).strokeBorder(.separator) }
        .overlayPreferenceValue(Text.LayoutKey.self) { layouts in
            GeometryReader { proxy in
                let slot = layouts.lazy.compactMap { shown in
                    shown.layout.cited.map { CGPoint(x: proxy[shown.origin].x + $0.midX, y: proxy[shown.origin].y + $0.midY) }
                }.first
                Color.clear.preference(key: CitationSlot.self, value: slot.map {
                    CGPoint(x: $0.x - Self.size.width / 2, y: $0.y - Self.size.height / 2)
                } ?? .zero)
            }
        }
        .contentShape(.rect(cornerRadius: WelcomeLayout.thumbnailRadius))
        .environment(\.colorScheme, night ? .dark : scheme)
    }

    private var words: some View {
        ZStack(alignment: .topLeading) {
            if night {
                VStack(alignment: .trailing, spacing: 0) {
                    ForEach(12..<26) { Text(verbatim: "\($0)").frame(height: 28) }
                }
                .font(.system(size: 11, design: .monospaced)).foregroundStyle(.tertiary).padding(.leading, DesignTokens.gapPage).padding(.top, WelcomeLayout.paperTop)
            }
            VStack(alignment: .leading, spacing: 0) {
                PlaceHeading(place: place).frame(height: 92, alignment: .topLeading)
                CitedWords.text([.init(sentence: CitedWords.first, citation: place.citation, current: true)])
                    .textRenderer(LandingInk(strength: place.id == .latex ? 0.38 : 0.16, shown: landed))
                    .font(place.font)
                    .lineSpacing(8)
                    .frame(width: 392, alignment: .topLeading)
                    .fixedSize(horizontal: false, vertical: true)
                StageLines(widths: [0.98, 0.9, 0.96, 0.82, 0.94, 0.5, 0.97, 0.88, 0.92, 0.7]).padding(.top, WelcomeLayout.paperTop)
            }
            .padding(.leading, left)
            .padding(.top, place.id == .anywhere ? 18 : 30)
        }
    }
}

/// The first line of a page, written as its place writes it.
struct PlaceHeading: View {
    let place: OnboardingPlace
    var finished = false

    private var heading: String { SettingsDeclaration.text(SettingsDeclaration.onboarding.opening.heading) }

    var body: some View {
        switch finished ? .word : place.id {
        case .latex:
            Text("\(Text(verbatim: "\\section").foregroundStyle(.teal))\(Text(verbatim: "{\(heading)}"))")
                .font(.system(size: 17, design: .monospaced))
        case .markdown:
            Text("\(Text(verbatim: "## ").foregroundStyle(.tertiary))\(Text(verbatim: heading))")
                .font(.system(size: 22, weight: .semibold, design: .monospaced))
        case .anywhere:
            let mail = SettingsDeclaration.onboarding.opening.mail
            VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                line(mail.to, mail.people)
                Divider()
                line(mail.subject, mail.topic)
            }
            .font(.system(size: 14))
            .frame(maxWidth: 392, alignment: .leading)
        case .googleDocs: Text(verbatim: heading).font(.system(size: 25))
        case .word, .libreOffice:
            Text(verbatim: "1  \(heading)").font(.system(size: 25, weight: .semibold, design: .serif))
        }
    }

    private func line(_ label: String, _ words: String) -> some View {
        HStack(spacing: DesignTokens.gapRelated) {
            Text(verbatim: SettingsDeclaration.text(label)).foregroundStyle(.secondary)
            Text(verbatim: SettingsDeclaration.text(words))
        }
    }
}

struct PlaceBar: View {
    static let height: CGFloat = 44
    let place: OnboardingPlace
    /// What the source becomes, on white paper.
    var finished = false
    @Environment(\.colorScheme) private var scheme

    /// LaTeX has a night-dark editor, so no two neighbours look alike.
    static func paper(_ place: OnboardingPlace, _ scheme: ColorScheme, finished: Bool = false) -> Color {
        if place.id == .latex, !finished { return Color(red: 0.12, green: 0.13, blue: 0.17) }
        return Color(nsColor: scheme == .dark ? .underPageBackgroundColor : .textBackgroundColor)
    }

    var body: some View {
        HStack(spacing: DesignTokens.gapRelated) {
            place.mark(20)
            Text(verbatim: SettingsDeclaration.text(finished ? place.finished ?? place.document : place.document))
            Spacer()
        }
        .font(.callout.weight(.medium))
        .foregroundStyle(.secondary)
        .padding(.horizontal, DesignTokens.gapSection)
        .frame(height: Self.height)
        .background(.quinary)
        .environment(\.colorScheme, place.id == .latex && !finished ? .dark : scheme)
    }
}

struct StageLines: View {
    let widths: [CGFloat]
    var width: CGFloat = 372

    var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapGroup) {
            ForEach(widths, id: \.self) { Capsule().fill(.quaternary).frame(width: width * $0, height: 7) }
        }
    }
}

/// The same papers, waiting around the setup pages.
struct StageShelf: View {
    @Environment(\.accessibilityReduceMotion) private var still

    var body: some View {
        TimelineView(.animation(minimumInterval: 1 / 30, paused: still)) { context in
            let time = still ? 0 : context.date.timeIntervalSinceReferenceDate
            GeometryReader { proxy in
                ForEach(Array(zip(SettingsDeclaration.onboarding.opening.shelf, StagePlace.all).enumerated()), id: \.offset) { index, shown in
                    let (paper, place) = shown
                    // Only the ones at the sides: the middle is for choosing.
                    if abs(place.x - 0.5) > 0.33 {
                        StagePage(paper: paper)
                            .scaleEffect(place.depth * 0.92)
                            .rotationEffect(.degrees(place.turn))
                            .blur(radius: (1 - place.depth) * 4)
                            .position(x: (0.5 + (place.x - 0.5) * 1.12) * proxy.size.width + sin(time * 0.5 + Double(index)) * 5 * place.depth,
                                      y: place.y * proxy.size.height + cos(time * 0.42 + Double(index) * 1.7) * 6 * place.depth)
                    }
                }
            }
        }
        .accessibilityHidden(true)
    }
}

/// Where each paper of the shelf stands, in the shelf's order.
private struct StagePlace {
    let x: CGFloat
    let y: CGFloat
    let depth: CGFloat
    let turn: Double

    static let all: [StagePlace] = [
        .init(x: 0.10, y: 0.20, depth: 0.95, turn: -7),
        .init(x: 0.90, y: 0.80, depth: 1.0, turn: 5),
        .init(x: 0.31, y: 0.12, depth: 0.62, turn: 4),
        .init(x: 0.88, y: 0.22, depth: 0.9, turn: 6),
        .init(x: 0.68, y: 0.10, depth: 0.6, turn: -4),
        .init(x: 0.13, y: 0.83, depth: 0.88, turn: 6),
        .init(x: 0.68, y: 0.93, depth: 0.66, turn: -3),
        .init(x: 0.02, y: 0.52, depth: 0.7, turn: 3),
        .init(x: 0.98, y: 0.51, depth: 0.7, turn: -5),
        .init(x: 0.36, y: 0.90, depth: 0.8, turn: -5),
    ]
}

private struct StagePage: View {
    let paper: OnboardingPaper
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        VStack(alignment: .leading, spacing: WelcomeLayout.wordGap) {
            Text(verbatim: paper.title)
                .font(.system(size: 13, weight: .semibold, design: .serif)).lineLimit(4)
                .fixedSize(horizontal: false, vertical: true)
            Text(verbatim: "\(paper.author), \(paper.year)")
                .font(.system(size: 9, design: .serif)).foregroundStyle(.secondary)
            VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                ForEach([1, 0.94, 0.98, 0.9, 0.96, 0.6], id: \.self) { width in
                    Capsule().fill(.quaternary).frame(width: 118 * width, height: 4)
                }
            }
            .padding(.top, DesignTokens.gapTight)
            Spacer(minLength: 0)
        }
        .padding(DesignTokens.gapSection)
        .frame(width: 150, height: 196, alignment: .topLeading)
        .background(Color(nsColor: scheme == .dark ? .underPageBackgroundColor : .textBackgroundColor), in: .rect(cornerRadius: DesignTokens.radiusCard))
        .overlay { RoundedRectangle(cornerRadius: DesignTokens.radiusCard).strokeBorder(.separator) }
        .compositingGroup()
        .shadow(color: .black.opacity(scheme == .dark ? 0.4 : 0.14), radius: 14, y: 8)
    }
}

/// A page that grows out of the one the person chose, as a window opens from its icon.
struct GrowsFrom: ViewModifier {
    @State private var source: CGRect?
    @State private var arrived = false
    @State private var visible = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    init(_ source: CGRect?) { _source = State(initialValue: source) }

    func body(content: Content) -> some View {
        let from = arrived || reduceMotion ? nil : source
        content
            .visualEffect { content, proxy in
                let frame = proxy.frame(in: .named("stage"))
                let scale = from.map { $0.width / max(1, frame.width) } ?? 1
                return content
                    .scaleEffect(scale, anchor: .topLeading)
                    .offset(x: from.map { $0.minX - frame.minX } ?? 0, y: from.map { $0.minY - frame.minY } ?? 0)
            }
            .opacity(visible || source == nil ? 1 : 0)
            .onAppear {
                withAnimation(.easeOut(duration: 0.12)) { visible = true }
                withAnimation(.spring(duration: 0.6, bounce: 0.16)) { arrived = true }
            }
    }
}

/// Words that wait until the ones before them are gone.
struct FadesIn: ViewModifier {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var visible = false

    func body(content: Content) -> some View {
        content.opacity(visible || reduceMotion ? 1 : 0)
            .onAppear { withAnimation(.easeOut(duration: 0.25).delay(0.18)) { visible = true } }
    }
}
