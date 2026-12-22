// The engine gives this disposable process an already opened PDF on stdin
// and one physical page number. Only Vision's on-device recognition runs here,
// or, given a width in pixels too, the page drawn as a PNG for previews.
import CoreGraphics
import Foundation
import ImageIO
import Vision

private struct PageText: Encodable {
    let pages = 1
    let text: [String]
}

private let maxPDFBytes = 256 * 1024 * 1024
private let maxPNGBytes = 8 * 1024 * 1024

/// The page on white, its longest side 2400 pixels, or exactly `wide`
/// pixels wide and at most eight times as tall, in colour.
private func image(of page: CGPDFPage, wide: Int? = nil) -> CGImage? {
    let box = page.getBoxRect(.cropBox)
    let longest = max(box.width, box.height)
    guard longest.isFinite, box.width > 0, box.height > 0 else { return nil }
    let sideways = page.rotationAngle % 180 != 0
    let across = sideways ? box.height : box.width
    let down = sideways ? box.width : box.height
    let scale = wide.map { CGFloat($0) / across } ?? 2400 / longest
    let width = wide ?? max(1, Int(ceil(across * scale)))
    var height = max(1, Int(ceil(down * scale)))
    if let wide { height = min(height, wide * 8) }
    let colour = wide != nil
    guard let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                                  space: colour ? CGColorSpaceCreateDeviceRGB() : CGColorSpaceCreateDeviceGray(),
                                  bitmapInfo: colour ? CGImageAlphaInfo.noneSkipLast.rawValue
                                      : CGImageAlphaInfo.none.rawValue) else { return nil }
    let frame = CGRect(x: 0, y: 0, width: width, height: height)
    context.setFillColor(gray: 1, alpha: 1)
    context.fill(frame)
    if wide != nil {
        // The drawing transform never enlarges a page: scale to pixels first,
        // and keep the top of a page cut at eight times its width.
        context.translateBy(x: 0, y: CGFloat(height) - down * scale)
        context.scaleBy(x: scale, y: scale)
        let size = CGRect(x: 0, y: 0, width: across, height: down)
        context.concatenate(page.getDrawingTransform(.cropBox, rect: size, rotate: 0, preserveAspectRatio: true))
    } else {
        context.concatenate(page.getDrawingTransform(.cropBox, rect: frame, rotate: 0, preserveAspectRatio: true))
    }
    context.drawPDFPage(page)
    return context.makeImage()
}

private func page() -> CGPDFPage? {
    guard let number = Int(CommandLine.arguments[1]), number > 0 else { return nil }
    var bytes = Data()
    do {
        while let chunk = try FileHandle.standardInput.read(upToCount: 1024 * 1024), !chunk.isEmpty {
            guard chunk.count <= maxPDFBytes - bytes.count else { return nil }
            bytes.append(chunk)
        }
    } catch {
        return nil
    }
    guard let provider = CGDataProvider(data: bytes as CFData),
          let document = CGPDFDocument(provider) else { return nil }
    return document.page(at: number)
}

/// The page as PNG bytes, `width` pixels wide.
private func drawn(width: Int) -> Data? {
    guard let page = page(), let bitmap = image(of: page, wide: width) else { return nil }
    let png = NSMutableData()
    guard let destination = CGImageDestinationCreateWithData(png, "public.png" as CFString, 1, nil) else { return nil }
    CGImageDestinationAddImage(destination, bitmap, nil)
    return CGImageDestinationFinalize(destination) && png.length <= maxPNGBytes ? png as Data : nil
}

private func recognize(_ request: VNRecognizeTextRequest) throws -> String? {
    guard let page = page(), let bitmap = image(of: page) else { return nil }
    try VNImageRequestHandler(cgImage: bitmap, options: [:]).perform([request])
    let ordered = request.results?.sorted { a, b in
        let rowA = Int((a.boundingBox.midY * 180).rounded())
        let rowB = Int((b.boundingBox.midY * 180).rounded())
        if rowA != rowB { return rowA > rowB }
        return a.boundingBox.minX < b.boundingBox.minX
    } ?? []
    return ordered.compactMap { $0.topCandidates(1).first?.string }.joined(separator: "\n")
}

if CommandLine.arguments.count == 3 {
    guard let width = Int(CommandLine.arguments[2]), (200...1600).contains(width),
          let png = drawn(width: width),
          (try? FileHandle.standardOutput.write(contentsOf: png)) != nil else { exit(1) }
    exit(0)
}
guard CommandLine.arguments.count == 2 else { exit(1) }
do {
    let request = VNRecognizeTextRequest()
    request.recognitionLevel = .accurate
    request.automaticallyDetectsLanguage = true
    guard let languages = try? request.supportedRecognitionLanguages(), !languages.isEmpty else {
        try FileHandle.standardOutput.write(contentsOf: JSONEncoder().encode(["refused": "unavailable"]))
        exit(0)
    }
    if let text = try recognize(request) {
        try FileHandle.standardOutput.write(contentsOf: JSONEncoder().encode(["read": PageText(text: [text])]))
    } else {
        exit(1)
    }
} catch {
    exit(1)
}
