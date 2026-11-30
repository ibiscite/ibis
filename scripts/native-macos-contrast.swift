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

    func contrast(in box: CGRect) -> Double? {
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
        return max(darkInk, lightInk)
    }
}

private typealias Reading = (text: String, ratio: Double)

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
                  let ratio = pixels.contrast(in: word.boundingBox) else { return nil }
            return (String(token), ratio)
        }
        return words.isEmpty ? nil : words
    }
}

private let screenshots = CommandLine.arguments.dropFirst()
private var passed = !screenshots.isEmpty
for path in screenshots {
    let url = URL(fileURLWithPath: path)
    let shot = url.deletingPathExtension().lastPathComponent
    do {
        let lines = try measure(url)
        let readings = lines.flatMap { $0 }
        guard lines.count >= 3, let weakest = readings.min(by: { $0.ratio < $1.ratio }) else {
            fputs("contrast \(shot): no readable text regions\n", stderr)
            passed = false
            continue
        }
        print(String(format: "contrast %@: %.2f:1 minimum across %d words", shot, weakest.ratio, readings.count))
        // Settings keeps the OS's own type and controls. Measure its pictures
        // as well, with the body-text gate applied to the picker and its panels.
        if !shot.contains("-settings-") {
            for reading in readings where reading.ratio < 4.5 {
                fputs(String(format: "contrast %@: %.2f:1 for %@ (minimum 4.5:1)\n",
                             shot, reading.ratio, reading.text), stderr)
                passed = false
            }
        }
    } catch {
        fputs("contrast \(shot): \(error.localizedDescription)\n", stderr)
        passed = false
    }
}
exit(passed ? 0 : 1)
