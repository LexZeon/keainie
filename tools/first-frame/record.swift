// SPDX-License-Identifier: MIT
// record <出图文件夹> <几秒> <进程号…>：只录这几个进程的窗口（桌面、别的程序、光标都不进画面，空的地方是品红的），画面变一次存一张 JPEG，
// 名字是离第一张多少毫秒；头一行打「起点 <系统开机以来的毫秒>」，好和程序自己的记录对时间。这些进程还没有窗口就等，最多 10 秒。
// 录的是它们最大的那扇窗口所在的屏幕。要「屏幕录制」的权限。
import AppKit
import CoreImage
import ScreenCaptureKit

let folder = CommandLine.arguments[1], seconds = Double(CommandLine.arguments[2])!
let processes = Set(CommandLine.arguments[3...].compactMap { Int32($0) })

final class Sink: NSObject, SCStreamOutput, SCStreamDelegate {
    var count = 0, first = 0.0
    let context = CIContext()

    func stream(_ stream: SCStream, didStopWithError error: Error) { print("停了", error); exit(1) }

    func stream(_ stream: SCStream, didOutputSampleBuffer buffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard let info = (CMSampleBufferGetSampleAttachmentsArray(buffer, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]])?.first,
              let status = info[.status] as? Int, status == SCFrameStatus.complete.rawValue, let image = buffer.imageBuffer else { return }
        let at = CMSampleBufferGetPresentationTimeStamp(buffer).seconds * 1000
        if first == 0 { first = at; print(String(format: "起点 %.1f", at)); fflush(stdout) }
        let url = URL(fileURLWithPath: String(format: "%@/%06d.jpg", folder, Int(at - first)))
        try? context.writeJPEGRepresentation(of: CIImage(cvPixelBuffer: image), to: url, colorSpace: CGColorSpace(name: CGColorSpace.sRGB)!)
        count += 1
    }
}

let sink = Sink()
_ = NSApplication.shared
let empty = CGColor(srgbRed: 1, green: 0, blue: 1, alpha: 1) // backgroundColor 这个属性不拿着它，要自己留住
Task {
    do {
        var found: (SCDisplay, [SCRunningApplication])?
        for _ in 0..<100 where found == nil {
            let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
            let windows = content.windows.filter { processes.contains($0.owningApplication?.processID ?? 0) }
            if let window = windows.max(by: { $0.frame.width * $0.frame.height < $1.frame.width * $1.frame.height }),
               let display = content.displays.first(where: { $0.frame.contains(CGPoint(x: window.frame.midX, y: window.frame.midY)) }) {
                found = (display, content.applications.filter { processes.contains($0.processID) })
            } else { try await Task.sleep(nanoseconds: 100_000_000) }
        }
        guard let (display, apps) = found else { print("没有这几个进程的窗口"); exit(1) }
        let settings = SCStreamConfiguration()
        settings.width = display.width
        settings.height = display.height
        settings.minimumFrameInterval = CMTime(value: 1, timescale: 60)
        settings.queueDepth = 8
        settings.showsCursor = false
        settings.backgroundColor = empty
        let stream = SCStream(filter: SCContentFilter(display: display, including: apps, exceptingWindows: []), configuration: settings, delegate: sink)
        try stream.addStreamOutput(sink, type: .screen, sampleHandlerQueue: DispatchQueue(label: "record"))
        try await stream.startCapture()
        try await Task.sleep(nanoseconds: UInt64(seconds * 1e9))
        try await stream.stopCapture()
        print("录了 \(sink.count) 张")
        exit(0)
    } catch { print("不成", error); exit(1) }
}
RunLoop.main.run()
