import AppKit

let arguments = CommandLine.arguments
let output = URL(fileURLWithPath: arguments[1], isDirectory: true)
let width = Int(arguments[2])!
let height = Int(arguments[3])!
let iconY = CGFloat(height - Int(arguments[4])!)
let center = CGFloat(width) / 2

func color(_ argument: Int) -> NSColor {
    let hex = Int(arguments[argument].dropFirst(), radix: 16)!
    return NSColor(srgbRed: CGFloat((hex >> 16) & 255) / 255,
                   green: CGFloat((hex >> 8) & 255) / 255,
                   blue: CGFloat(hex & 255) / 255, alpha: 1)
}

for scale in [1, 2] {
    let bitmap = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: width * scale, pixelsHigh: height * scale,
        bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
        bytesPerRow: 0, bitsPerPixel: 0
    )!
    NSGraphicsContext.saveGraphicsState()
    let context = NSGraphicsContext(bitmapImageRep: bitmap)!
    NSGraphicsContext.current = context
    context.cgContext.scaleBy(x: CGFloat(scale), y: CGFloat(scale))

    // Finder gives the icons and labels their system appearance. The banner is
    // opaque so the instruction has the same contrast in either appearance.
    color(6).setFill()
    NSBezierPath(roundedRect: NSRect(x: 46, y: CGFloat(height) - 87, width: CGFloat(width) - 92, height: 57),
                 xRadius: 14, yRadius: 14).fill()
    color(7).setStroke()
    let border = NSBezierPath(roundedRect: NSRect(x: 46.5, y: CGFloat(height) - 86.5, width: CGFloat(width) - 93, height: 56),
                              xRadius: 13.5, yRadius: 13.5)
    border.lineWidth = 1
    border.stroke()

    let instruction = NSAttributedString(string: arguments[5], attributes: [
        .font: NSFont.systemFont(ofSize: 24, weight: .semibold),
        .foregroundColor: color(8),
    ])
    let size = instruction.size()
    instruction.draw(at: NSPoint(x: center - size.width / 2, y: CGFloat(height) - 58.5 - size.height / 2))

    color(9).setStroke()
    let arrow = NSBezierPath()
    arrow.move(to: NSPoint(x: center - 22, y: iconY))
    arrow.line(to: NSPoint(x: center + 21, y: iconY))
    arrow.move(to: NSPoint(x: center + 10, y: iconY + 11))
    arrow.line(to: NSPoint(x: center + 21, y: iconY))
    arrow.line(to: NSPoint(x: center + 10, y: iconY - 11))
    arrow.lineWidth = 3
    arrow.lineCapStyle = .round
    arrow.lineJoinStyle = .round
    arrow.stroke()
    NSGraphicsContext.restoreGraphicsState()

    try bitmap.tiffRepresentation(using: .lzw, factor: 0)!
        .write(to: output.appendingPathComponent("background-\(scale).tiff"))
}
