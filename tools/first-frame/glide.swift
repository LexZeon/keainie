// SPDX-License-Identifier: MIT
// glide <x,y+停几毫秒>…：从系统入口发鼠标，光标一站一站滑过去（每站之间走 150 毫秒），像人的手。click 开头的那一站到了点一下左键。
// 坐标是屏幕上的点，左上角是 0,0。动的是真的光标：有人在用电脑时别跑。
import AppKit

let source = CGEventSource(stateID: .combinedSessionState)

func send(_ type: CGEventType, _ point: CGPoint) {
    CGEvent(mouseEventSource: source, mouseType: type, mouseCursorPosition: point, mouseButton: .left)!.post(tap: .cghidEventTap)
}

var at = CGEvent(source: nil)!.location
for word in CommandLine.arguments.dropFirst() {
    let click = word.hasPrefix("click"), numbers = word.dropFirst(click ? 5 : 0).split(whereSeparator: { ",+".contains($0) }).compactMap { Double($0) }
    guard numbers.count == 3 else { print("看不懂 \(word)"); exit(1) }
    let to = CGPoint(x: numbers[0], y: numbers[1])
    for step in 1...12 {
        let f = Double(step) / 12
        send(.mouseMoved, CGPoint(x: at.x + (to.x - at.x) * f, y: at.y + (to.y - at.y) * f))
        usleep(12500)
    }
    at = to
    print(String(format: "%.1f 到 %@", CACurrentMediaTime() * 1000, word))
    fflush(stdout)
    if click { for type in [CGEventType.leftMouseDown, .leftMouseUp] { send(type, to); usleep(60000) } }
    usleep(useconds_t(numbers[2] * 1000))
}
