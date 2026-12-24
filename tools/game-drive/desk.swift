// SPDX-License-Identifier: MIT
// desk：看一眼桌面（谁在最前面、键鼠多久没动、一个程序的窗口），和把一个程序叫到最前面。只用公开接口，不用辅助功能的权限。
//   desk now                    开机以来的毫秒数（CLOCK_UPTIME_RAW），和交完记录、时刻表是同一个钟
//   desk idle                   键盘鼠标几秒没动过，两个数：真的硬件；连程序从系统入口发的一起算
//   desk kinds                  同上，按键、修饰键、移动、点、滚、拖各算各的：分得清是真有人在用，还是只有一种信号在响
//   desk front                  最前面的是谁、光标在哪、能不能发系统事件、从前到后头 14 扇窗口（只打程序名，不打标题）
//   desk windows <进程号>       这个进程的所有窗口：号 层 显示｜藏 x y 宽 高 标题（标题要「屏幕录制」的权限，没有就是空的）
//   desk window <进程号> [字]   它在屏幕上最大的那扇（给了字的，标题里要有）：号 x y 宽 高。没有就答 1。给 screencapture -l 用
//   desk raise [--dry] <进程号> 找一处露在外面的、属于它的地方点一下，让它到最前面；找不到就不点、答 1。--dry 只说会点哪
// raise 真的点鼠标：先用 idle 看有没有人在用，点完等 8 秒再用 act（这一下从系统入口发，act 会当成有人在用）。drive.sh raise 两样都做了。
// Wine 开的游戏叫 activate 常常叫不动，点一下才行，所以有这一样。
import AppKit
import CoreGraphics

func fail(_ why: String, _ code: Int32 = 2) -> Never {
    FileHandle.standardError.write((why + "\n").data(using: .utf8)!)
    exit(code)
}

struct Window {
    var number = 0, layer = 0, alpha = 1.0, owner: pid_t = 0, program = "", title = "", shown = false, frame = CGRect.zero
}

/// 系统答的次序就是从前到后
func windows(_ options: CGWindowListOption) -> [Window] {
    let all = CGWindowListCopyWindowInfo(options, kCGNullWindowID) as? [[String: Any]] ?? []
    return all.map { w in
        var one = Window()
        one.number = w[kCGWindowNumber as String] as? Int ?? 0
        one.layer = w[kCGWindowLayer as String] as? Int ?? 0
        one.alpha = w[kCGWindowAlpha as String] as? Double ?? 1
        one.owner = pid_t(w[kCGWindowOwnerPID as String] as? Int ?? 0)
        one.program = w[kCGWindowOwnerName as String] as? String ?? ""
        one.title = w[kCGWindowName as String] as? String ?? ""
        one.shown = w[kCGWindowIsOnscreen as String] as? Bool ?? false
        if let b = w[kCGWindowBounds as String] as? [String: Double] {
            one.frame = CGRect(x: b["X"] ?? 0, y: b["Y"] ?? 0, width: b["Width"] ?? 0, height: b["Height"] ?? 0)
        }
        return one
    }
}

func numbers(_ r: CGRect) -> String { "\(Int(r.minX)) \(Int(r.minY)) \(Int(r.width)) \(Int(r.height))" }

// 一样一样地问，不问「随便哪种」：那一种里混着蓝牙之类的空信号，会一直是 0
let kinds: [(String, CGEventType)] = [
    ("按键", .keyDown), ("修饰键", .flagsChanged), ("移动", .mouseMoved), ("左键", .leftMouseDown), ("右键", .rightMouseDown),
    ("滚", .scrollWheel), ("拖", .leftMouseDragged), ("右拖", .rightMouseDragged),
]
func still(_ from: CGEventSourceStateID, _ kind: CGEventType) -> Int { Int(CGEventSource.secondsSinceLastEventType(from, eventType: kind)) }
func idle(_ from: CGEventSourceStateID) -> Int { kinds.map { still(from, $0.1) }.min()! }

func raise(_ pid: pid_t, dry: Bool) {
    let front = { NSWorkspace.shared.frontmostApplication }
    if front()?.processIdentifier == pid { print("已经在最前面"); return }
    let all = windows([.optionOnScreenOnly, .excludeDesktopElements])
    // 程序坞、菜单栏的窗口铺满整块屏，大半是透明的，不算挡着；别家浮在上面的面板算
    let solid = all.filter { $0.layer == 0 || ($0.layer > 0 && $0.alpha > 0 && $0.program != "Dock" && $0.program != "Window Server") }
    func owner(_ p: CGPoint) -> pid_t? { solid.first { $0.frame.insetBy(dx: -1, dy: -1).contains(p) }?.owner }
    // 贴着左右两边找：中间一段，再是最底下一条（别的窗口都躲着程序坞，那一条常常只剩全屏的游戏）
    var spot: CGPoint?
    for window in all where window.owner == pid && window.layer == 0 {
        for screen in screens() {
            let f = window.frame.intersection(screen)
            if f.isNull || f.width < 100 || f.height < 100 { continue }
            let middle = Array(stride(from: f.minY + f.height * 0.28, to: f.minY + f.height * 0.83, by: 50))
            for x in [f.minX + 2, f.maxX - 4] {
                for y in middle + [52, 40, 24, 8].map({ f.maxY - $0 }) where spot == nil {
                    if owner(CGPoint(x: x, y: y)) == pid && owner(CGPoint(x: x + 2, y: y)) == pid { spot = CGPoint(x: x, y: y) }
                }
            }
        }
    }
    guard let at = spot else { fail("没有露出来的地方，不点", 1) }
    if dry { print("会点 \(Int(at.x)),\(Int(at.y))"); return }
    let source = CGEventSource(stateID: .hidSystemState)
    for kind in [CGEventType.mouseMoved, .leftMouseDown, .leftMouseUp] {
        CGEvent(mouseEventSource: source, mouseType: kind, mouseCursorPosition: at, mouseButton: .left)?.post(tap: .cghidEventTap)
        usleep(80_000)
    }
    RunLoop.current.run(until: Date().addingTimeInterval(0.8)) // 最前面是谁，要转一下才跟着更新
    print("点了 \(Int(at.x)),\(Int(at.y))，最前面的是 \(front()?.localizedName ?? "？")")
    if front()?.processIdentifier != pid { exit(1) }
}

func screens() -> [CGRect] {
    var ids = [CGDirectDisplayID](repeating: 0, count: 16), n: UInt32 = 0
    CGGetActiveDisplayList(16, &ids, &n)
    return ids.prefix(Int(n)).map { CGDisplayBounds($0) }
}

var args = Array(CommandLine.arguments.dropFirst())
let what = args.isEmpty ? "" : args.removeFirst()
let dry = args.first == "--dry"
if dry { args.removeFirst() }
func process() -> pid_t {
    guard let first = args.first, let pid = pid_t(first), pid > 0 else { fail("要一个进程号") }
    return pid
}
switch what {
case "now":
    print(String(format: "%.3f", Double(clock_gettime_nsec_np(CLOCK_UPTIME_RAW)) / 1e6))
case "idle":
    print(idle(.hidSystemState), idle(.combinedSessionState))
case "kinds":
    for (name, kind) in kinds { print(name, still(.hidSystemState, kind), still(.combinedSessionState, kind)) }
case "front":
    let at = CGEvent(source: nil)?.location ?? .zero, front = NSWorkspace.shared.frontmostApplication
    print("最前面", front?.localizedName ?? "没有", front?.processIdentifier ?? 0)
    print("光标 \(Int(at.x)),\(Int(at.y))，\(CGPreflightPostEventAccess() ? "能" : "不能")发系统事件")
    for w in windows([.optionOnScreenOnly, .excludeDesktopElements]).prefix(14) { print(w.owner, "层", w.layer, "透明度", w.alpha, numbers(w.frame), w.program) }
case "windows":
    let pid = process()
    for w in windows([.optionAll]) where w.owner == pid { print(w.number, w.layer, w.shown ? "显示" : "藏", numbers(w.frame), w.title) }
case "window":
    let pid = process(), word = args.count > 1 ? args[1] : ""
    let mine = windows([.optionOnScreenOnly]).filter { $0.owner == pid && (word.isEmpty || $0.title.contains(word)) }
    guard let best = mine.max(by: { $0.frame.width * $0.frame.height < $1.frame.width * $1.frame.height }) else { exit(1) }
    print(best.number, numbers(best.frame))
case "raise":
    raise(process(), dry: dry)
default:
    fail("用法：desk now｜idle｜kinds｜front｜windows <进程号>｜window <进程号> [标题里的字]｜raise [--dry] <进程号>")
}
