// SPDX-License-Identifier: MIT
// 里程碑 M11 用：dock <进程号> [图标.png]，问系统这个进程在程序坞里叫什么、是哪个包、图标什么样（NSRunningApplication）。
// 打一行：名字、包 ID、是不是平常的程序（在程序坞里），中间是制表符。
// dock window <文件夹> <不算的文件夹> <秒>：等到从 <文件夹> 里开起来的程序有窗口在屏幕上（CGWindowListCopyWindowInfo，
// 只看是谁的、多大，不用录屏的授权），打它的进程号和那一刻的时间
// dock scale：屏幕里最大的倍数（一倍、两倍屏），底座的鼠标坐标用它
import AppKit

if CommandLine.arguments.count == 2, CommandLine.arguments[1] == "scale" {
    print(Int(NSScreen.screens.map(\.backingScaleFactor).max() ?? 1))
    exit(0)
}

if CommandLine.arguments.count == 5, CommandLine.arguments[1] == "window" {
    let (folder, skipped) = (CommandLine.arguments[2] + "/", CommandLine.arguments[3] + "/")
    let end = Date().addingTimeInterval(Double(CommandLine.arguments[4])!)
    while Date() < end {
        let all = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as? [[String: Any]] ?? []
        for window in all {
            guard let owner = window[kCGWindowOwnerPID as String] as? pid_t,
                  let bounds = window[kCGWindowBounds as String] as? NSDictionary,
                  let frame = CGRect(dictionaryRepresentation: bounds), frame.width > 100, frame.height > 60 else { continue }
            var path = [CChar](repeating: 0, count: 4096)
            guard proc_pidpath(owner, &path, 4096) > 0 else { continue }
            let program = String(cString: path)
            if program.hasPrefix(folder), !program.hasPrefix(skipped) {
                print("\(owner)\t\(Date().timeIntervalSince1970)")
                exit(0)
            }
        }
        usleep(10_000)
    }
    exit(1)
}

guard CommandLine.arguments.count > 1, let pid = pid_t(CommandLine.arguments[1]),
      let app = NSRunningApplication(processIdentifier: pid) else {
    print("-\t-\t-")
    exit(1)
}
print("\(app.localizedName ?? "-")\t\(app.bundleIdentifier ?? "-")\t\(app.activationPolicy == .regular)")
if CommandLine.arguments.count > 2, let icon = app.icon {
    let side = 128
    let picture = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: side, pixelsHigh: side, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true,
        isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: picture)
    icon.draw(in: NSRect(x: 0, y: 0, width: side, height: side))
    NSGraphicsContext.current?.flushGraphics()
    try! picture.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: CommandLine.arguments[2]))
}
