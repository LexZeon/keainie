// SPDX-License-Identifier: MIT
// mouse <几秒> <进程号…>：每 30 毫秒问一次系统「这个进程那扇小窗口（100 到 320 宽）正中那一点，鼠标归谁」，变了就打一行「<第几毫秒> 接住｜穿过去」。
// 系统让点击穿过全透明的窗口，Windows 不会：还没画过的窗口也得接住。
import AppKit

_ = NSApplication.shared
let processes = Set(CommandLine.arguments.dropFirst(2).compactMap { Int($0) })
let start = Date(), end = start.addingTimeInterval(Double(CommandLine.arguments[1])!)
var last = ""
while Date() < end {
    let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    var now = ""
    for window in windows {
        guard let owner = window[kCGWindowOwnerPID as String] as? Int, processes.contains(owner), let number = window[kCGWindowNumber as String] as? Int,
              let bounds = window[kCGWindowBounds as String] as? [String: Double], let width = bounds["Width"], width > 100, width < 320 else { continue }
        let point = NSPoint(x: bounds["X"]! + width / 2, y: NSScreen.screens[0].frame.height - bounds["Y"]! - bounds["Height"]! / 2)
        now = NSWindow.windowNumber(at: point, belowWindowWithWindowNumber: 0) == number ? "接住" : "穿过去"
    }
    if now != last && !now.isEmpty { print(Int(Date().timeIntervalSince(start) * 1000), now) }
    last = now
    RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.03))
}
