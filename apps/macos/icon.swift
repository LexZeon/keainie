// Keainie 的应用图标（B77，ADR 0076）：构建时用代码画，不进 git 的是生成出来的 PNG 和 icns。MIT。
// 原创图案：粉紫渐变的圆角方块上一个捏捏团子（「可爱捏」）。不用 Windows 的四格窗户，也不用任何商标。
// 用法：icon <输出的 .iconset 目录>，再用 iconutil -c icns 打包。
import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

func rgb(_ hex: UInt32, _ alpha: CGFloat = 1) -> CGColor {
    let c = { (shift: UInt32) in CGFloat((hex >> shift) & 0xff) / 255 }
    return CGColor(srgbRed: c(16), green: c(8), blue: c(0), alpha: alpha)
}

/// 在 1024×1024 的画布坐标里画（原点在左下角），再按 `size` 缩放。
func draw(_ ctx: CGContext, size: Int) {
    let s = CGFloat(size) / 1024
    ctx.scaleBy(x: s, y: s)
    let space = CGColorSpace(name: CGColorSpace.sRGB)!

    // 底板：macOS 图标网格的 824×824 圆角方块，下面一层淡阴影
    let body = CGRect(x: 100, y: 100, width: 824, height: 824)
    let bodyPath = CGPath(roundedRect: body, cornerWidth: 186, cornerHeight: 186, transform: nil)
    ctx.saveGState()
    ctx.setShadow(offset: CGSize(width: 0, height: -12), blur: 28, color: rgb(0x2a1840, 0.35))
    ctx.addPath(bodyPath)
    ctx.setFillColor(rgb(0xd9a8e8))
    ctx.fillPath()
    ctx.restoreGState()
    ctx.saveGState()
    ctx.addPath(bodyPath)
    ctx.clip()
    let bg = CGGradient(colorsSpace: space, colors: [rgb(0xffc2d4), rgb(0xc8b2ff)] as CFArray, locations: [0, 1])!
    ctx.drawLinearGradient(bg, start: CGPoint(x: 300, y: 924), end: CGPoint(x: 724, y: 100),
                           options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
    ctx.restoreGState()

    // 团子：扁扁的白色软团，底下稍宽
    let mochi = CGMutablePath()
    mochi.move(to: CGPoint(x: 512, y: 262))
    mochi.addCurve(to: CGPoint(x: 806, y: 400), control1: CGPoint(x: 700, y: 262), control2: CGPoint(x: 806, y: 300))
    mochi.addCurve(to: CGPoint(x: 512, y: 736), control1: CGPoint(x: 806, y: 600), control2: CGPoint(x: 690, y: 736))
    mochi.addCurve(to: CGPoint(x: 218, y: 400), control1: CGPoint(x: 334, y: 736), control2: CGPoint(x: 218, y: 600))
    mochi.addCurve(to: CGPoint(x: 512, y: 262), control1: CGPoint(x: 218, y: 300), control2: CGPoint(x: 324, y: 262))
    mochi.closeSubpath()
    ctx.saveGState()
    ctx.setShadow(offset: CGSize(width: 0, height: -14), blur: 24, color: rgb(0x6b3f8f, 0.30))
    ctx.addPath(mochi)
    ctx.setFillColor(rgb(0xffffff))
    ctx.fillPath()
    ctx.restoreGState()
    ctx.saveGState()
    ctx.addPath(mochi)
    ctx.clip()
    let shade = CGGradient(colorsSpace: space, colors: [rgb(0xffffff), rgb(0xfde9f1)] as CFArray, locations: [0.45, 1])!
    ctx.drawLinearGradient(shade, start: CGPoint(x: 512, y: 736), end: CGPoint(x: 512, y: 262), options: [])
    ctx.restoreGState()

    // 腮红
    ctx.setFillColor(rgb(0xff8fb0, 0.55))
    for x in [356.0, 668.0] {
        ctx.fillEllipse(in: CGRect(x: x - 42, y: 430 - 24, width: 84, height: 48))
    }
    // 眼睛和高光
    let ink = rgb(0x3b2e4a)
    for x in [420.0, 604.0] {
        ctx.setFillColor(ink)
        ctx.fillEllipse(in: CGRect(x: x - 25, y: 510 - 32, width: 50, height: 64))
        ctx.setFillColor(rgb(0xffffff))
        ctx.fillEllipse(in: CGRect(x: x - 13, y: 522, width: 18, height: 18))
    }
    // ω 形的小嘴
    ctx.setStrokeColor(ink)
    ctx.setLineWidth(13)
    ctx.setLineCap(.round)
    ctx.addArc(center: CGPoint(x: 494, y: 458), radius: 18, startAngle: .pi, endAngle: 2 * .pi, clockwise: false)
    ctx.addArc(center: CGPoint(x: 530, y: 458), radius: 18, startAngle: .pi, endAngle: 2 * .pi, clockwise: false)
    ctx.strokePath()

    // 右上角一颗四角星，像被捏了一下闪出来的
    let star = CGMutablePath()
    let (cx, cy, r, w): (CGFloat, CGFloat, CGFloat, CGFloat) = (772, 772, 62, 16)
    star.move(to: CGPoint(x: cx, y: cy + r))
    star.addQuadCurve(to: CGPoint(x: cx + r, y: cy), control: CGPoint(x: cx + w, y: cy + w))
    star.addQuadCurve(to: CGPoint(x: cx, y: cy - r), control: CGPoint(x: cx + w, y: cy - w))
    star.addQuadCurve(to: CGPoint(x: cx - r, y: cy), control: CGPoint(x: cx - w, y: cy - w))
    star.addQuadCurve(to: CGPoint(x: cx, y: cy + r), control: CGPoint(x: cx - w, y: cy + w))
    ctx.addPath(star)
    ctx.setFillColor(rgb(0xffffff, 0.92))
    ctx.fillPath()
}

func png(size: Int, to url: URL) throws {
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    guard let ctx = CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0,
                              space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
    else { throw NSError(domain: "icon", code: 1) }
    draw(ctx, size: size)
    guard let image = ctx.makeImage(),
          let dest = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil)
    else { throw NSError(domain: "icon", code: 2) }
    CGImageDestinationAddImage(dest, image, nil)
    guard CGImageDestinationFinalize(dest) else { throw NSError(domain: "icon", code: 3) }
}

let args = CommandLine.arguments
guard args.count == 2 else {
    FileHandle.standardError.write("用法：icon <输出的 .iconset 目录>\n".data(using: .utf8)!)
    exit(2)
}
let dir = URL(fileURLWithPath: args[1])
try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
for base in [16, 32, 128, 256, 512] {
    try png(size: base, to: dir.appendingPathComponent("icon_\(base)x\(base).png"))
    try png(size: base * 2, to: dir.appendingPathComponent("icon_\(base)x\(base)@2x.png"))
}
