// SPDX-License-Identifier: MIT
// act：把按键、点击、挪鼠标照一条时间线发给一个程序，几样可以叠着来（边跑边转视角、同时攻击、跳）。
//   act [--dry] [--for <毫秒>] [--marks <时刻表> <这一段叫什么>] <进程号> <动作>…
// 动作写成「什么@从第几毫秒+多久」，后面加「*几遍/每隔几毫秒」就重来：
//   k13@0+3000            按住键码 13（W）三秒。常用的键码：W 13、S 1、A 0、D 2、空格 49、回车 36、Shift 56
//   L@500+80*10/400       左键点 10 下，每下按 80 毫秒，每 400 毫秒一下；R 是右键
//   M12,0@0+1000          每 16 毫秒挪 (12, 0)，挪一秒
// --for 到这么多毫秒就全停（重复的动作不用自己算几遍正好）；--marks 开始时往时刻表里记一行「毫秒 段名」，停下时记一行「毫秒 站」，
// 给 tools/gpu-health/frames.py 按段算；--dry 只把时间线打出来，什么都不发。
// 按键、点击只发给这个进程，不经最前面的程序。挪鼠标是从系统入口发的，会动真的光标：游戏把光标圈在窗口里以后，Wine 从系统入口收，
// 只发给进程的收不到（手册 v5-88：量了几版「边跑边转视角」，镜头其实没转）。所以每挪一下以前都核对最前面的就是这个程序，不是就全停。
// 键鼠 8 秒内动过就不发。只有鼠标动过的，和时刻表里上一段的「站」对：动得比它晚就是别人，早的是自己上一段挪的。
// 发到一半有人按键、点、滚也停，停的时候按着的都松开；只挪鼠标的这时候认不出来，和我们自己挪的分不开。
// 退出码：0 做完了；1 有人在用、它不在最前面、或者被叫停，这一段不能拿来量；2 用法不对。
import AppKit
import CoreGraphics

func fail(_ why: String, _ code: Int32 = 2) -> Never {
    FileHandle.standardError.write((why + "\n").data(using: .utf8)!)
    exit(code)
}

struct Act {
    var kind: Character = "k", code: CGKeyCode = 0, dx = 0.0, dy = 0.0, from = 0.0, long = 0.0
    var name: String { kind == "k" ? "键 \(code)" : kind == "M" ? "挪 \(dx),\(dy)" : kind == "L" ? "左键" : "右键" }
}

/// 一个动作写开成一下一下的；看不懂就停
func parse(_ text: String) -> [Act] {
    func bad() -> Never { fail("看不懂这个动作：\(text)") }
    let half = text.split(separator: "@", omittingEmptySubsequences: false)
    guard half.count == 2, let kind = half[0].first else { bad() }
    var one = Act(kind: kind), times = 1, every = 0.0
    let rest = half[0].dropFirst()
    switch kind {
    case "k":
        guard let code = CGKeyCode(String(rest)) else { bad() }
        one.code = code
    case "M":
        let d = rest.split(separator: ",").compactMap { Double($0) }
        guard d.count == 2 else { bad() }
        (one.dx, one.dy) = (d[0], d[1])
    case "L", "R": guard rest.isEmpty else { bad() }
    default: bad()
    }
    let when = half[1].split(separator: "*", omittingEmptySubsequences: false)
    if when.count == 2 {
        let again = when[1].split(separator: "/")
        guard again.count == 2, let n = Int(again[0]), let gap = Double(again[1]), n > 0, n <= 100_000, gap > 0 else { bad() }
        (times, every) = (n, gap)
    } else if when.count != 1 { bad() }
    let span = when[0].split(separator: "+").compactMap { Double($0) }
    guard span.count == 2, span[0] >= 0, span[1] > 0 else { bad() }
    one.long = span[1]
    return (0..<times).map { i in
        var each = one
        each.from = span[0] + Double(i) * every
        return each
    }
}

var args = Array(CommandLine.arguments.dropFirst())
var dry = false, limit = Double.infinity, table = "", part = ""
while let first = args.first, first.hasPrefix("--") {
    args.removeFirst()
    switch first {
    case "--dry": dry = true
    case "--for":
        guard let text = args.first, let ms = Double(text), ms > 0 else { fail("--for 后面要毫秒数") }
        limit = ms
        args.removeFirst()
    case "--marks":
        guard args.count >= 2, !args[1].isEmpty, !args[1].contains("\n") else { fail("--marks 后面要时刻表和段名") }
        (table, part) = (args[0], args[1])
        args.removeFirst(2)
    default: fail("不认识 \(first)")
    }
}
guard args.count >= 2, let pid = pid_t(args[0]), pid > 0 else {
    fail("用法：act [--dry] [--for <毫秒>] [--marks <时刻表> <段名>] <进程号> <动作>…（动作怎么写见文件开头）")
}
let acts = args.dropFirst().flatMap(parse).filter { $0.from < limit }
let end = min(limit, acts.map { $0.from + $0.long }.max() ?? 0)
if dry {
    for a in acts.sorted(by: { $0.from < $1.from }) { print("第 \(Int(a.from)) 毫秒起 \(Int(min(a.long, limit - a.from))) 毫秒：\(a.name)") }
    print("一共 \(acts.count) 下，\(Int(end)) 毫秒")
    exit(0)
}

func uptime() -> Double { Double(clock_gettime_nsec_np(CLOCK_UPTIME_RAW)) / 1e6 }

/// 真键盘、真点击、真滚轮几秒没动过。这几样我们只发给进程，不从系统入口发，不会算到自己头上；移动会，所以不看
func someone() -> Double {
    [CGEventType.keyDown, .flagsChanged, .leftMouseDown, .rightMouseDown, .scrollWheel].map { CGEventSource.secondsSinceLastEventType(.hidSystemState, eventType: $0) }.min()!
}
if someone() < 8 { fail("有人在用，不发", 1) }
// 游戏把光标拨回中间用的 CGWarpMouseCursorPosition 不产生事件（CGRemoteOperation.h 里写的），不会算进来。ACT_MOVED 给自测用：当成这么多秒前动过
let moved = ProcessInfo.processInfo.environment["ACT_MOVED"].flatMap { Double($0) }
    ?? CGEventSource.secondsSinceLastEventType(.hidSystemState, eventType: .mouseMoved)
if moved < 8 {
    let marks = (try? String(contentsOfFile: table, encoding: .utf8))?.split(separator: "\n") ?? []
    let ours = marks.last { $0.hasSuffix(" 站") }.flatMap { Double($0.prefix { $0 != " " }) } ?? -.infinity
    if uptime() - moved * 1000 > ours + 250 { fail("有人在用：鼠标 \(Int(moved)) 秒前动过，不是我们挪的，不发", 1) }
}

let source = CGEventSource(stateID: .privateState)
var stop = false
func press(_ a: Act, _ down: Bool) {
    if a.kind == "k" {
        CGEvent(keyboardEventSource: source, virtualKey: a.code, keyDown: down)?.postToPid(pid)
        return
    }
    let left = a.kind == "L", at = CGEvent(source: nil)?.location ?? .zero
    let type: CGEventType = left ? (down ? .leftMouseDown : .leftMouseUp) : (down ? .rightMouseDown : .rightMouseUp)
    let event = CGEvent(mouseEventSource: source, mouseType: type, mouseCursorPosition: at, mouseButton: left ? .left : .right)
    event?.setIntegerValueField(.mouseEventClickState, value: 1)
    event?.postToPid(pid)
}
func move(_ dx: Double, _ dy: Double) {
    guard NSWorkspace.shared.frontmostApplication?.processIdentifier == pid else {
        print("它不在最前面，停手")
        stop = true
        return
    }
    // 真鼠标到了屏幕边，位置就停住，挪了多少照给
    let at = CGEvent(source: nil)?.location ?? .zero
    var screen: CGDirectDisplayID = 0, n: UInt32 = 0
    CGGetDisplaysWithPoint(at, 1, &screen, &n)
    let edge = CGDisplayBounds(n > 0 ? screen : CGMainDisplayID())
    let to = CGPoint(x: min(max(at.x + dx, edge.minX), edge.maxX - 1), y: min(max(at.y + dy, edge.minY), edge.maxY - 1))
    let event = CGEvent(mouseEventSource: source, mouseType: .mouseMoved, mouseCursorPosition: to, mouseButton: .left)
    event?.setDoubleValueField(.mouseEventDeltaX, value: dx)
    event?.setDoubleValueField(.mouseEventDeltaY, value: dy)
    event?.setIntegerValueField(.mouseEventDeltaX, value: Int64(dx))
    event?.setIntegerValueField(.mouseEventDeltaY, value: Int64(dy))
    event?.post(tap: .cghidEventTap)
}
func mark(_ name: String) {
    if table.isEmpty { return }
    let line = String(format: "%.3f ", uptime()) + name + "\n"
    guard let to = fopen(table, "a") else { fail("写不了 \(table)") }
    fputs(line, to)
    fclose(to)
}

// 被停掉的时候也要把按着的松开，不然游戏里一直往前走。终端的窗口关掉收到的是 HUP
for one in [SIGINT, SIGTERM, SIGHUP] { signal(one) { _ in stop = true } }
var held = [Bool](repeating: false, count: acts.count)
mark(part)
let start = DispatchTime.now().uptimeNanoseconds
while !stop {
    let now = Double(DispatchTime.now().uptimeNanoseconds - start) / 1e6
    if now >= end { break }
    var dx = 0.0, dy = 0.0
    for i in acts.indices {
        let on = now >= acts[i].from && now < acts[i].from + acts[i].long
        if acts[i].kind == "M" {
            if on { (dx, dy) = (dx + acts[i].dx, dy + acts[i].dy) }
        } else if on != held[i] {
            held[i] = on
            press(acts[i], on)
        }
    }
    if dx != 0 || dy != 0 { move(dx, dy) }
    if someone() < 0.5 {
        print("有人动了，停手")
        stop = true
    }
    RunLoop.current.run(mode: .default, before: Date()) // 让「最前面是谁」跟着更新
    usleep(16_000)
}
for i in acts.indices where held[i] { press(acts[i], false) }
mark("站")
exit(stop ? 1 : 0)
