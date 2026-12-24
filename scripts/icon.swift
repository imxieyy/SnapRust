// Run with "swift scripts/icon.swift <directory>.iconset" before iconutil.
import AppKit
import ImageIO
import UniformTypeIdentifiers

private enum IconError: Error {
    case expectedIconsetDirectory, renderingFailed, writeFailed(URL)
}

private let space = CGColorSpace(name: CGColorSpace.sRGB)!

private func color(_ hex: Int, _ alpha: CGFloat = 1) -> CGColor {
    NSColor(srgbRed: CGFloat(hex >> 16 & 255) / 255,
            green: CGFloat(hex >> 8 & 255) / 255,
            blue: CGFloat(hex & 255) / 255, alpha: alpha).cgColor
}

private func paint(_ c: CGContext, _ shape: CGPath, _ colors: [CGColor],
                   _ start: CGPoint, _ end: CGPoint) {
    c.saveGState()
    c.addPath(shape)
    c.clip()
    let ramp = CGGradient(colorsSpace: space, colors: colors as CFArray, locations: nil)!
    c.drawLinearGradient(ramp, start: start, end: end,
                         options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
    c.restoreGState()
}

// A continuous-curvature tile, inset to match the optical size of macOS icons.
private func tile() -> CGPath {
    let p = CGMutablePath()
    p.move(to: CGPoint(x: 512, y: 100))
    for i in 0..<4 {
        let t = CGAffineTransform(translationX: 512, y: 512)
            .rotated(by: CGFloat(i) * .pi / 2)
        p.addLine(to: CGPoint(x: 116, y: -412), transform: t)
        p.addCurve(to: CGPoint(x: 349, y: -349),
                   control1: CGPoint(x: 238, y: -412),
                   control2: CGPoint(x: 300, y: -398), transform: t)
        p.addCurve(to: CGPoint(x: 412, y: -116),
                   control1: CGPoint(x: 398, y: -300),
                   control2: CGPoint(x: 412, y: -238), transform: t)
    }
    p.closeSubpath()
    return p
}

private func drawTile(_ c: CGContext, unit: CGFloat) {
    let shape = tile()
    c.saveGState()
    c.setShadow(offset: CGSize(width: 0, height: -14 * unit), blur: 26 * unit,
                color: color(0x0F132B, 0.31))
    c.addPath(shape)
    c.setFillColor(color(0x0B0C13))
    c.fillPath()
    c.restoreGState()
    paint(c, shape, [color(0x40424C), color(0x22242E), color(0x0B0C13)],
          CGPoint(x: 393, y: 97), CGPoint(x: 601, y: 927))

    let rim = shape.copy(strokingWithWidth: 6, lineCap: .round, lineJoin: .round, miterLimit: 1)
    paint(c, rim, [color(0xFFFFFF, 0.6), color(0xFFFFFF, 0.06), color(0x14162B, 0.18)],
          CGPoint(x: 416, y: 100), CGPoint(x: 604, y: 924))
}

private func viewfinder() -> CGPath {
    let frame = CGMutablePath()
    for i in 0..<4 {
        let t = CGAffineTransform(translationX: 512, y: 512)
            .rotated(by: CGFloat(i) * .pi / 2)
        frame.move(to: CGPoint(x: -270, y: -134), transform: t)
        frame.addArc(tangent1End: CGPoint(x: -270, y: -270),
                     tangent2End: CGPoint(x: -134, y: -270), radius: 78, transform: t)
        frame.addLine(to: CGPoint(x: -134, y: -270), transform: t)
    }
    return frame.copy(strokingWithWidth: 61, lineCap: .round, lineJoin: .round, miterLimit: 1)
}

// Outline the R explicitly to keep its shape independent of installed fonts.
// The menu bar has its own 18-point version in native/macos/desktop/StatusIcon.m.
private func letterR() -> CGPath {
    let r = CGMutablePath()
    r.move(to: CGPoint(x: 375, y: 665))
    r.addLine(to: CGPoint(x: 375, y: 370))
    r.addQuadCurve(to: CGPoint(x: 413, y: 332), control: CGPoint(x: 375, y: 332))
    r.addLine(to: CGPoint(x: 530, y: 332))
    r.addCurve(to: CGPoint(x: 665, y: 456), control1: CGPoint(x: 615, y: 332),
               control2: CGPoint(x: 665, y: 379))
    r.addCurve(to: CGPoint(x: 594, y: 566), control1: CGPoint(x: 665, y: 509),
               control2: CGPoint(x: 639, y: 550))
    r.addLine(to: CGPoint(x: 670, y: 667))
    r.addCurve(to: CGPoint(x: 658, y: 690), control1: CGPoint(x: 679, y: 678),
               control2: CGPoint(x: 673, y: 690))
    r.addLine(to: CGPoint(x: 598, y: 690))
    r.addCurve(to: CGPoint(x: 568, y: 673), control1: CGPoint(x: 584, y: 690),
               control2: CGPoint(x: 576, y: 685))
    r.addLine(to: CGPoint(x: 505, y: 578))
    r.addLine(to: CGPoint(x: 462, y: 578))
    r.addLine(to: CGPoint(x: 462, y: 665))
    r.addQuadCurve(to: CGPoint(x: 437, y: 690), control: CGPoint(x: 462, y: 690))
    r.addLine(to: CGPoint(x: 400, y: 690))
    r.addQuadCurve(to: CGPoint(x: 375, y: 665), control: CGPoint(x: 375, y: 690))
    r.closeSubpath()

    // Opposite winding cuts the opening out of the letter.
    r.move(to: CGPoint(x: 462, y: 406))
    r.addLine(to: CGPoint(x: 462, y: 507))
    r.addLine(to: CGPoint(x: 527, y: 507))
    r.addCurve(to: CGPoint(x: 527, y: 406), control1: CGPoint(x: 597, y: 507),
               control2: CGPoint(x: 597, y: 406))
    r.closeSubpath()
    return r
}

private func drawMark(_ c: CGContext, unit: CGFloat) {
    let letter = letterR()
    c.saveGState()
    c.setShadow(offset: CGSize(width: 0, height: -11 * unit), blur: 17 * unit,
                color: color(0x00020A, 0.6))
    c.beginTransparencyLayer(auxiliaryInfo: nil)
    paint(c, viewfinder(), [color(0xFFFFFF), color(0xF5F5F8), color(0xD8DAE4)],
          CGPoint(x: 462, y: 225), CGPoint(x: 592, y: 800))
    paint(c, letter, [color(0xFFAC62), color(0xFF7038), color(0xFF421B)],
          CGPoint(x: 414, y: 317), CGPoint(x: 557, y: 708))
    let edge = letter.copy(strokingWithWidth: 3.2, lineCap: .round, lineJoin: .round, miterLimit: 1)
    paint(c, edge, [color(0xFFE0A1, 0.72), color(0xFF8E50, 0.2), color(0xFB3010, 0.35)],
          CGPoint(x: 480, y: 332), CGPoint(x: 554, y: 695))
    c.endTransparencyLayer()
    c.restoreGState()
}

private func render(side: Int) throws -> CGImage {
    // Supersample the small Finder icons instead of shrinking a single large PNG.
    let pixels = max(side, min(512, side * 4))
    func canvas(_ size: Int) throws -> CGContext {
        guard let ctx = CGContext(data: nil, width: size, height: size, bitsPerComponent: 8,
                                  bytesPerRow: 0, space: space,
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { throw IconError.renderingFailed }
        return ctx
    }
    let c = try canvas(pixels)
    let unit = CGFloat(pixels) / 1024
    c.translateBy(x: 0, y: CGFloat(pixels))
    c.scaleBy(x: unit, y: -unit)
    drawTile(c, unit: unit)
    drawMark(c, unit: unit)
    guard let image = c.makeImage() else { throw IconError.renderingFailed }
    if pixels == side { return image }
    let output = try canvas(side)
    output.interpolationQuality = .high
    output.draw(image, in: CGRect(x: 0, y: 0, width: side, height: side))
    guard let result = output.makeImage() else { throw IconError.renderingFailed }
    return result
}

guard CommandLine.arguments.count == 2, CommandLine.arguments[1].hasSuffix(".iconset") else {
    throw IconError.expectedIconsetDirectory
}
let directory = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
for size in [16, 32, 128, 256, 512] {
    for scale in 1...2 {
        let suffix = scale == 2 ? "@2x" : ""
        let url = directory.appendingPathComponent("icon_\(size)x\(size)\(suffix).png")
        let image = try render(side: size * scale)
        guard let writer = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil)
        else { throw IconError.writeFailed(url) }
        CGImageDestinationAddImage(writer, image, nil)
        guard CGImageDestinationFinalize(writer) else { throw IconError.writeFailed(url) }
    }
}
