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

private typealias Reading = (text: String, ratio: Double, box: CGRect, background: Double)

private func measure(_ url: URL) throws -> [[Reading]] {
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
    return (request.results ?? []).compactMap { observation -> [Reading]? in
        guard let text = observation.topCandidates(1).first else { return nil }
        let words = text.string.split(whereSeparator: \.isWhitespace).compactMap { token -> Reading? in
            // Vision can identify an icon or visual separator as punctuation.
            guard token.contains(where: { $0.isLetter || $0.isNumber }),
                  let word = try? text.boundingBox(for: token.startIndex..<token.endIndex),
                  let contrast = pixels.contrast(in: word.boundingBox) else { return nil }
            return (String(token), contrast.ratio, word.boundingBox, contrast.background)
        }
        return words.isEmpty ? nil : words
    }
}

/// Only the system-drawn placeholder in the empty Settings search field.
private func settingsSearchPrompt(in line: [Reading], rightToLeft: Bool) -> [Reading] {
    let field = CGRect(x: rightToLeft ? 0.73 : 0.036, y: 0.795, width: 0.235, height: 0.105)
    let words = line.filter { field.contains($0.box) }
    return words.map(\.text) == ["Search", "Settings"] ? words : []
}

/// Vision sometimes reports the Settings search magnifier as a letter.
private func isSettingsSearchGlyph(_ word: Reading, beside prompt: [Reading], rightToLeft: Bool) -> Bool {
    guard ["q", "o"].contains(word.text.lowercased()), word.box.width <= 0.02 else { return false }
    return prompt.contains { part in
        let gap = rightToLeft ? word.box.minX - part.box.maxX : part.box.minX - word.box.maxX
        return abs(part.box.midY - word.box.midY) <= 0.02 && (-0.002...0.035).contains(gap)
    }
}

/// Vision sometimes reads the pull-down arrow beside Actions as a letter.
private func isActionsChevron(_ word: Reading, among words: [Reading]) -> Bool {
    guard word.text.lowercased() == "v" else { return false }
    return words.contains { label in
        label.text == "Actions" && word.box.width < label.box.width / 2
            && abs(label.box.midY - word.box.midY) < label.box.height / 3
            && (0...label.box.width).contains(word.box.minX - label.box.maxX)
    }
}

/// Stock Settings pickers retain the system's own drawing. The neighbouring
/// labels and matching idle fills distinguish a selected segment from text.
private func selectedSettingsSegment(_ reading: Reading, among readings: [Reading]) -> String? {
    let name: String
    let options: [String]
    switch reading.text {
    case "System":
        name = "Appearance"
        options = ["System", "Light", "Dark"]
    case "Smaller", "Default", "Larger":
        name = "Text Size"
        options = ["Smaller", "Default", "Larger"]
    default:
        return nil
    }
    let idleLabels = options.filter { $0 != reading.text }
    let neighbours = readings.filter { candidate in
        idleLabels.contains(candidate.text)
            && abs(candidate.box.midY - reading.box.midY) < reading.box.height / 2
            && abs(candidate.box.midX - reading.box.midX) < reading.box.width * 4
    }
    guard let first = neighbours.first(where: { $0.text == idleLabels[0] }),
          let second = neighbours.first(where: { $0.text == idleLabels[1] }),
          abs(first.background - second.background) < 0.025,
          abs(reading.background - first.background) > 0.04,
          abs(reading.background - second.background) > 0.04 else { return nil }
    return name
}

// Pair two text roles on the same card. Both use readable system ink while
// the supporting role stays smaller than the control's label.
/// Each role's width per character: Vision's line heights vary with padding, its widths do not.
private func settingsType(in lines: [[Reading]]) -> (label: Double, supporting: Double)? {
    guard let label = lines.first(where: { $0.map(\.text) == ["Open", "at", "login"] }),
          let supporting = lines.first(where: { $0.map(\.text).starts(with: ["Keeps", "the", "shortcut"]) })
    else { return nil }
    func perCharacter(_ line: [Reading]) -> Double {
        Double(line.reduce(CGRect.null) { $0.union($1.box) }.width) / Double(line.map(\.text).joined(separator: " ").count)
    }
    return (perCharacter(label), perCharacter(supporting))
}

private let minimumContrast = 4.5
private var screenshots = CommandLine.arguments.dropFirst()
private var regionsDirectory: URL?
if screenshots.first == "--regions", let directory = screenshots.dropFirst().first {
    regionsDirectory = URL(fileURLWithPath: directory, isDirectory: true)
    screenshots = screenshots.dropFirst(2)
}
private var passed = !screenshots.isEmpty
for path in screenshots {
    let url = URL(fileURLWithPath: path)
    let shot = url.deletingPathExtension().lastPathComponent
    do {
        let state = shot.split(separator: "-", maxSplits: 1).last ?? ""
        let settings = state.hasPrefix("settings-")
        let rightToLeft = state == "settings-right-to-left"
        let regions = regionsDirectory
            .flatMap { try? String(contentsOf: $0.appendingPathComponent(url.lastPathComponent), encoding: .utf8) }?
            .split(whereSeparator: \.isNewline).compactMap { line -> (role: Substring, box: CGRect)? in
                let parts = line.split(separator: ",")
                let bounds = parts.dropFirst().compactMap { Double($0) }
                guard let role = parts.first, bounds.count == 4, bounds.allSatisfy(\.isFinite) else { return nil }
                return (role, CGRect(x: bounds[0], y: bounds[1], width: bounds[2], height: bounds[3]))
            } ?? []
        let symbols = regions.filter { $0.role == "symbol" }
        let sheet = regions.first { $0.role == "active-sheet" }?.box
        let lines = try measure(url).map { line in
            line.filter { word in
                (sheet?.contains(word.box) ?? true)
                    && !symbols.contains { $0.box.insetBy(dx: -0.002, dy: -0.002).contains(word.box) }
            }
        }.filter { !$0.isEmpty }
        if ["settings-general", "settings-general-larger", "settings-general-increase-contrast"].contains(state) {
            if let type = settingsType(in: lines) {
                if type.supporting >= type.label {
                    fputs("contrast \(shot): supporting text is no smaller than the row label\n", stderr)
                    passed = false
                }
            } else {
                fputs("contrast \(shot): could not measure both text roles on the Open at login card\n", stderr)
                passed = false
            }
        }
        let recognized = lines.flatMap { $0 }
        let words = recognized.filter { settings || !isActionsChevron($0, among: recognized) }
        let prompt = settings ? lines.flatMap { settingsSearchPrompt(in: $0, rightToLeft: rightToLeft) } : []
        let nativeControls = regions.filter { ["default-button", "disabled-button", "sidebar-selection", "window-subtitle", "placeholder"].contains($0.role) }
        let glassButtons = regions.filter { $0.role == "glass-button" }
        let readings = words.filter { word in
            guard word.ratio < minimumContrast else { return true }
            let role: String
            if let control = nativeControls.first(where: { region in
                let bounds = region.box.insetBy(dx: -0.002, dy: -0.002)
                if region.role == "sidebar-selection" {
                    // Vision can let the last word overhang the native label.
                    return bounds.minY <= word.box.minY && word.box.maxY <= bounds.maxY
                        && (bounds.minX...bounds.maxX).contains(word.box.midX)
                }
                return bounds.contains(word.box)
            }) {
                role = switch control.role {
                case "default-button": "the native default button"
                case "disabled-button": "the unavailable delivery button"
                case "sidebar-selection": "the native selected sidebar row"
                case "window-subtitle": "the native window subtitle"
                default: "the native text field prompt"
                }
            } else if prompt.contains(where: { $0.box == word.box }) {
                role = "the native Settings search prompt"
            } else if settings, isSettingsSearchGlyph(word, beside: prompt, rightToLeft: rightToLeft) {
                role = "the native Settings search magnifier"
            } else if settings, let name = selectedSettingsSegment(word, among: words) {
                role = "the native selected \(name) segment"
            } else if shot.hasPrefix("dark-"), word.ratio >= 3.8,
                      glassButtons.contains(where: { $0.box.insetBy(dx: -0.002, dy: -0.002).contains(word.box) }) {
                role = "native button text over dark glass"
            } else {
                return true
            }
            print(String(format: "contrast %@: %.2f:1 for %@ (documented departure)", shot, word.ratio, role))
            return false
        }
        let expectedLines = switch state {
        case "copy-receipt", "copy-receipt-long": 1
        default: 3
        }
        guard lines.count >= expectedLines, let weakest = readings.min(by: { $0.ratio < $1.ratio }) else {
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
