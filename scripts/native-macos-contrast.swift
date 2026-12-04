// Measure rendered text against its surrounding glass in native review PNGs.
import CoreGraphics
import CoreML
import Foundation
import ImageIO
import Vision

private struct Screenshot {
    let width: Int
    let height: Int
    let rgba: [UInt8]

    init(_ image: CGImage) throws {
        width = image.width
        height = image.height
        guard let space = CGColorSpace(name: CGColorSpace.sRGB),
              let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8,
                                      bytesPerRow: width * 4, space: space,
                                      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue),
              let data = context.data else { throw CocoaError(.fileReadCorruptFile) }
        context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
        let count = width * height * 4
        rgba = Array(UnsafeBufferPointer(start: data.bindMemory(to: UInt8.self, capacity: count), count: count))
    }

    private static let linear = (0...255).map { value -> Double in
        let channel = Double(value) / 255
        return channel <= 0.04045 ? channel / 12.92 : pow((channel + 0.055) / 1.055, 2.4)
    }

    private func luminance(x: Int, y: Int) -> Double {
        let offset = (y * width + x) * 4
        return 0.2126 * Self.linear[Int(rgba[offset])] + 0.7152 * Self.linear[Int(rgba[offset + 1])]
            + 0.0722 * Self.linear[Int(rgba[offset + 2])]
    }

    /// The luminance most pixels share inside the text's bounds: the window's
    /// own surface, never the backdrop around it.
    func surface(in box: CGRect) -> Double {
        var bins = [Int](repeating: 0, count: 64)
        let top = max(0, Int((1 - box.maxY) * Double(height)))
        let bottom = min(height, Int(ceil((1 - box.minY) * Double(height))))
        let left = max(0, Int(box.minX * Double(width)))
        let right = min(width, Int(ceil(box.maxX * Double(width))))
        for y in stride(from: top, to: bottom, by: 2) {
            for x in stride(from: left, to: right, by: 2) { bins[min(63, Int(luminance(x: x, y: y) * 64))] += 1 }
        }
        return (Double(bins.indices.max { bins[$0] < bins[$1] } ?? 0) + 0.5) / 64
    }

    /// Whether the word's fill ends just above and just below the line, as a
    /// button's bezel does. A selected result row's fill runs on into the
    /// row's other line.
    func isEnclosed(_ box: CGRect, background: Double) -> Bool {
        let top = Int((1 - box.maxY) * Double(height)), bottom = Int((1 - box.minY) * Double(height))
        let reach = Int(Double(bottom - top) * 0.8)
        let left = max(0, Int(box.minX * Double(width))), right = min(width, Int(box.maxX * Double(width)))
        func differs(_ y: Int) -> Bool {
            guard y >= 0, y < height, right > left else { return true }
            let row = stride(from: left, to: right, by: 2).map { luminance(x: $0, y: y) }.sorted()
            return abs(row[row.count / 2] - background) > 0.03
        }
        return differs(top - reach) && differs(bottom + reach)
    }

    /// The footer's own glass, read in the gap left of the Actions button's bezel.
    func glass(leftOf box: CGRect) -> Double? {
        let x = Int((box.minX - box.height * 1.2 * Double(height) / Double(width)) * Double(width))
        let top = Int((1 - box.maxY) * Double(height)), bottom = Int((1 - box.minY) * Double(height))
        guard x >= 0, top >= 0, bottom <= height, bottom > top else { return nil }
        let column = (top..<bottom).map { luminance(x: x, y: $0) }.sorted()
        return column[column.count / 2]
    }

    func contrast(in box: CGRect) -> (ratio: Double, background: Double)? {
        let left = max(0, Int(box.minX * Double(width)))
        let right = min(width, Int(ceil(box.maxX * Double(width))))
        let top = max(0, Int((1 - box.maxY) * Double(height)))
        let bottom = min(height, Int(ceil((1 - box.minY) * Double(height))))
        guard right - left >= 3, bottom - top >= 4 else { return nil }
        var values: [Double] = []
        for y in top..<bottom {
            for x in left..<right { values.append(luminance(x: x, y: y)) }
        }
        values.sort()
        // The glass fills most of the word box. The high-contrast end of the
        // distribution contains glyph interiors. Ignore isolated extreme pixels
        // and antialiasing around the strokes.
        let background = values[values.count / 2]
        let tail = max(2, values.count / 100)
        let darkInk = (background + 0.05) / (values[tail] + 0.05)
        let lightInk = (values[values.count - 1 - tail] + 0.05) / (background + 0.05)
        return (max(darkInk, lightInk), background)
    }
}

private typealias Reading = (text: String, ratio: Double, box: CGRect, background: Double, enclosed: Bool)

private func measure(_ url: URL) throws -> (lines: [[Reading]], surface: Double, glass: Double?) {
    guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
          let image = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
        throw CocoaError(.fileReadCorruptFile)
    }
    let pixels = try Screenshot(image)
    let request = VNRecognizeTextRequest()
    request.recognitionLevel = .accurate
    request.usesLanguageCorrection = false
    for (stage, devices) in try request.supportedComputeStageDevices {
        if let cpu = devices.first(where: { device in
            if case .cpu = device { return true }
            return false
        }) {
            request.setComputeDevice(cpu, for: stage)
        }
    }
    try VNImageRequestHandler(cgImage: image).perform([request])
    let lines = (request.results ?? []).compactMap { observation -> [Reading]? in
        guard let text = observation.topCandidates(1).first else { return nil }
        let words = text.string.split(whereSeparator: \.isWhitespace).compactMap { token -> Reading? in
            // Vision can identify an icon or visual separator as punctuation.
            guard token.contains(where: { $0.isLetter || $0.isNumber }),
                  let word = try? text.boundingBox(for: token.startIndex..<token.endIndex),
                  let contrast = pixels.contrast(in: word.boundingBox) else { return nil }
            return (String(token), contrast.ratio, word.boundingBox, contrast.background,
                    pixels.isEnclosed(word.boundingBox, background: contrast.background))
        }
        return words.isEmpty ? nil : words
    }
    let bounds = lines.joined().map(\.box).reduce(CGRect.null) { $0.union($1) }
    let actions = lines.joined().first { $0.text == "Actions" }
    return (lines, bounds.isNull ? 0 : pixels.surface(in: bounds), actions.flatMap { pixels.glass(leftOf: $0.box) })
}

/// Vision can read the Settings magnifier and sidebar symbols as letters.
private func isSettingsIcon(_ box: CGRect, rightToLeft: Bool) -> Bool {
    let iconColumn = CGRect(x: rightToLeft ? 0.943 : 0.020, y: 0.55, width: 0.037, height: 0.31)
    return iconColumn.contains(box)
}

/// Only the system-drawn placeholder in the empty Settings search field.
private func settingsSearchPrompt(in line: [Reading], rightToLeft: Bool) -> [Reading] {
    let field = CGRect(x: rightToLeft ? 0.73 : 0.036, y: 0.795, width: 0.235, height: 0.065)
    let words = line.filter { field.contains($0.box) }
    return words.map(\.text) == ["Search", "Settings"] ? words : []
}

/// The selected System segment retains the system's own drawing. Locate the
/// segment by its neighbours so this also works at Larger Text and in RTL.
private func isSelectedAppearanceSegment(_ reading: Reading, among readings: [Reading]) -> Bool {
    guard reading.text == "System" else { return false }
    let neighbours = readings.filter { candidate in
        (candidate.text == "Light" || candidate.text == "Dark")
            && abs(candidate.box.midY - reading.box.midY) < reading.box.height / 2
            && abs(candidate.box.midX - reading.box.midX) < reading.box.width * 4
    }
    guard let light = neighbours.first(where: { $0.text == "Light" }),
          let dark = neighbours.first(where: { $0.text == "Dark" }) else { return false }
    // The two idle segments share a fill. Check that System has its own fill
    // before accepting the departure.
    return abs(light.background - dark.background) < 0.025
        && abs(reading.background - light.background) > 0.04
        && abs(reading.background - dark.background) > 0.04
}

/// A word on a fill that is not the panel's own surface may sit inside a
/// system button: the default button's accent, a bordered button's bezel or
/// a disabled control. The system draws that text; the floor is for Ibis's
/// own. A button's fill ends just above and below its title, and footer
/// buttons share the Actions button's row on a fill other than the footer's
/// glass, which holds Ibis's own citation text. A selected result row is
/// Ibis's own drawing: its fill runs on into the row's other line.
private func isOnSystemControl(_ reading: Reading, surface: Double, glass: Double?, among words: [Reading]) -> Bool {
    guard abs(reading.background - surface) > 0.04 else { return false }
    let footer = words.first(where: { $0.text == "Actions" })?.box
    let onFooter = footer.map { abs(reading.box.midY - $0.midY) < $0.height / 2 } ?? false
        && glass.map { abs(reading.background - $0) > 0.04 } ?? false
    // A title's words share one bezel; the rounded ends can hide it from one word.
    let enclosed = reading.enclosed || words.contains { other in
        other.enclosed && abs(other.background - reading.background) < 0.02
            && abs(other.box.midY - reading.box.midY) < reading.box.height / 2
            && min(abs(other.box.minX - reading.box.maxX), abs(reading.box.minX - other.box.maxX)) < reading.box.height
    }
    guard enclosed || onFooter else { return false }
    return !words.contains { other in
        let rise = abs(other.box.midY - reading.box.midY)
        return !other.enclosed && abs(other.background - reading.background) < 0.02
            && rise > reading.box.height / 2 && rise < reading.box.height * 2.5
            && other.box.maxX > reading.box.minX - reading.box.height * 4
            && other.box.minX < reading.box.maxX + reading.box.height * 4
    }
}

/// The paste permission alert is the system's own. Its two buttons stack
/// on the lowest two rows.
private func isAlertButton(_ reading: Reading, state: Substring, among words: [Reading]) -> Bool {
    guard state == "permission" else { return false }
    let below = words.filter { $0.box.midY < reading.box.midY - reading.box.height / 2 }
    let rows = below.reduce(into: [CGFloat]()) { rows, word in
        if !rows.contains(where: { abs($0 - word.box.midY) < word.box.height / 2 }) { rows.append(word.box.midY) }
    }
    return rows.count < 2
}

/// States whose footer controls are disabled by design; WCAG exempts inactive controls.
private let inactiveFooterStates: Set<String> = ["no-matches", "reloading"]

private func isInactiveFooter(_ reading: Reading, state: Substring, among words: [Reading]) -> Bool {
    guard inactiveFooterStates.contains(String(state)), let lowest = words.min(by: { $0.box.midY < $1.box.midY })
    else { return false }
    return abs(reading.box.midY - lowest.box.midY) < lowest.box.height
}

// Compare two roles on the same Settings card. A palette test alone cannot
// catch a view that draws its label with an inherited foreground style.
private func settingsInk(in lines: [[Reading]]) -> (label: Double, quiet: Double)? {
    let label = lines.first { $0.map(\.text) == ["Open", "at", "login"] }
    let quiet = lines.first { $0.map(\.text).starts(with: ["Keeps", "the", "shortcut"]) }
    guard let label = label?.map(\.ratio).min(), let quiet = quiet?.map(\.ratio).max() else { return nil }
    return (label, quiet)
}

private let minimumContrast = 4.5
private let maximumQuietContrastFraction = 0.7
private let screenshots = CommandLine.arguments.dropFirst()
private var passed = !screenshots.isEmpty
for path in screenshots {
    let url = URL(fileURLWithPath: path)
    let shot = url.deletingPathExtension().lastPathComponent
    do {
        let state = shot.split(separator: "-", maxSplits: 1).last ?? ""
        let settings = state.hasPrefix("settings-")
        let rightToLeft = state == "settings-right-to-left"
        let measured = try measure(url)
        let lines = measured.lines.map { line in
            line.filter { !settings || !isSettingsIcon($0.box, rightToLeft: rightToLeft) }
        }.filter { !$0.isEmpty }
        if ["settings-general", "settings-general-larger", "settings-general-increase-contrast"].contains(state) {
            if let ink = settingsInk(in: lines) {
                print(String(format: "contrast %@: %.2f:1 for the label, %.2f:1 for supporting text",
                             shot, ink.label, ink.quiet))
                if ink.quiet > maximumQuietContrastFraction * ink.label {
                    fputs("contrast \(shot): supporting text contrast exceeds 70% of label contrast\n", stderr)
                    passed = false
                }
            } else {
                fputs("contrast \(shot): could not measure both text roles on the Open at login card\n", stderr)
                passed = false
            }
        }
        let words = lines.flatMap { $0 }
        let prompt = settings ? lines.flatMap { settingsSearchPrompt(in: $0, rightToLeft: rightToLeft) } : []
        let readings = words.filter { word in
            guard word.ratio < minimumContrast else { return true }
            let role: String
            if !settings {
                if isOnSystemControl(word, surface: measured.surface, glass: measured.glass, among: words) {
                    role = "a system control's own drawing"
                } else if isAlertButton(word, state: state, among: words) {
                    role = "the system alert's own buttons"
                } else if isInactiveFooter(word, state: state, among: words) {
                    role = "a disabled footer control"
                } else {
                    return true
                }
            } else if prompt.contains(where: { $0.box == word.box }) {
                role = "the native Settings search prompt"
            } else if isSelectedAppearanceSegment(word, among: words) {
                role = "the native selected Appearance segment"
            } else {
                return true
            }
            print(String(format: "contrast %@: %.2f:1 for %@ on %@ (documented departure)", shot, word.ratio, word.text, role))
            return false
        }
        // The permission guide holds two lines; every other shot holds at least three.
        guard lines.count >= (state == "permission-guide" ? 2 : 3), let weakest = readings.min(by: { $0.ratio < $1.ratio }) else {
            fputs("contrast \(shot): no readable text regions\n", stderr)
            passed = false
            continue
        }
        print(String(format: "contrast %@: %.2f:1 minimum across %d words", shot, weakest.ratio, readings.count))
        for reading in readings where reading.ratio < minimumContrast {
            fputs(String(format: "contrast %@: %.2f:1 for %@ (minimum %.1f:1)\n",
                         shot, reading.ratio, reading.text, minimumContrast), stderr)
            passed = false
        }
    } catch {
        fputs("contrast \(shot): \(error.localizedDescription)\n", stderr)
        passed = false
    }
}
exit(passed ? 0 : 1)
