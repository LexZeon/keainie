// 验收用（ADR 0320）：环境变量 KEAINIE_APP_SCRIPT 给一个文件，照它一行行在 Keainie.app 自己的窗口里点，和底座的合成输入是一对。
// 只碰这个进程自己的窗口，不发系统的键盘鼠标，不要辅助功能、录屏的授权；没设这个变量时什么都不做。
// 每行一件，做完一件往 <文件>.log 里记一行（成了是 ok，没成是 no），都做完了记 done：
// - wait <毫秒>
// - until <字>：等到看得见的窗口里有这几个字（标题、按钮、标签、文字框），最多 180 秒
// - press <按钮上的字>；select <表格里哪一行的字>；pick <弹出按钮里的一项>
// - shot <文件>：最前面的窗口画成 PNG
// - quit：退出 Keainie
import AppKit

enum AppScript {
    static func start() {
        guard let path = ProcessInfo.processInfo.environment["KEAINIE_APP_SCRIPT"], !path.isEmpty,
              let text = try? String(contentsOfFile: path, encoding: .utf8) else { return }
        FileManager.default.createFile(atPath: path + ".log", contents: nil)
        guard let log = FileHandle(forWritingAtPath: path + ".log") else { return }
        Thread.detachNewThread {
            for line in text.split(separator: "\n") {
                let word = line.prefix { $0 != " " }
                let rest = String(line.dropFirst(word.count + 1))
                let done = perform(String(word), rest)
                log.write(Data("\(done ? "ok" : "no")\t\(line)\n".utf8))
            }
            log.write(Data("done\n".utf8))
        }
    }

    private static func perform(_ word: String, _ rest: String) -> Bool {
        switch word {
        case "wait":
            usleep((UInt32(rest) ?? 0) * 1000)
            return true
        case "until": return tries(1800) { views().contains { texts($0).contains { $0.contains(rest) } } || titles().contains { $0.contains(rest) } }
        case "press": return tries(50) { press(rest) } && clicked.wait(timeout: .now() + 30) == .success
        case "select": return tries(50) { select(rest) }
        case "pick": return tries(50) { pick(rest) }
        case "shot": return onMain { shot(rest) }
        case "quit":
            // 退出时这条线程跟着没了，等不到回话
            CFRunLoopPerformBlock(CFRunLoopGetMain(), CFRunLoopMode.commonModes.rawValue) { NSApp.terminate(nil) }
            CFRunLoopWakeUp(CFRunLoopGetMain())
            return true
        default: return false
        }
    }

    /// 每 0.1 秒试一次，窗口、按钮可能还没出来
    private static func tries(_ most: Int, _ what: @escaping () -> Bool) -> Bool {
        for _ in 0..<most {
            if onMain(what) { return true }
            usleep(100_000)
        }
        return false
    }

    /// 在主线程上做。提示框开着时主队列不转（它自己就是在主队列里弹的），所以排到 run loop 里
    private static func onMain(_ what: @escaping () -> Bool) -> Bool {
        let ready = DispatchSemaphore(value: 0)
        var answer = false
        CFRunLoopPerformBlock(CFRunLoopGetMain(), CFRunLoopMode.commonModes.rawValue) {
            answer = what()
            ready.signal()
        }
        CFRunLoopWakeUp(CFRunLoopGetMain())
        return ready.wait(timeout: .now() + 30) == .success && answer
    }

    private static func windows() -> [NSWindow] {
        let all = NSApp.windows.filter { $0.isVisible }
        let front = NSApp.modalWindow ?? NSApp.keyWindow
        return all.filter { $0 === front } + all.filter { $0 !== front }
    }

    private static func titles() -> [String] { windows().map(\.title) }

    private static func views() -> [NSView] {
        func inside(_ view: NSView) -> [NSView] { [view] + view.subviews.flatMap(inside) }
        return windows().compactMap(\.contentView).flatMap(inside).filter { !$0.isHiddenOrHasHiddenAncestor }
    }

    private static func texts(_ view: NSView) -> [String] {
        switch view {
        case let button as NSButton: return [button.title]
        case let field as NSTextField: return [field.stringValue]
        case let text as NSTextView: return [text.string]
        default: return []
        }
    }

    /// 点下去了。等到它才走下一步：run loop 把排着的几块一批取走，点了弹出提示框的，和它同一批的要等框关了才轮到
    private static let clicked = DispatchSemaphore(value: 0)

    /// 照人点按钮的路走：按钮灰着的点不了
    private static func press(_ title: String) -> Bool {
        let button = views().compactMap { $0 as? NSButton }.first { $0.title == title && $0.isEnabled }
        guard let button else { return false }
        // 点了可能弹出提示框、在里面转起来：排到下一轮去点，先回话
        CFRunLoopPerformBlock(CFRunLoopGetMain(), CFRunLoopMode.commonModes.rawValue) {
            clicked.signal()
            button.performClick(nil)
        }
        CFRunLoopWakeUp(CFRunLoopGetMain())
        return true
    }

    private static func select(_ text: String) -> Bool {
        for table in views().compactMap({ $0 as? NSTableView }) {
            for row in 0..<table.numberOfRows {
                guard let cell = table.view(atColumn: 0, row: row, makeIfNecessary: true) else { continue }
                let found = ([cell] + cell.subviews + cell.subviews.flatMap(\.subviews)).contains { texts($0).contains(text) }
                if found {
                    table.selectRowIndexes([row], byExtendingSelection: false)
                    return true
                }
            }
        }
        return false
    }

    private static func pick(_ title: String) -> Bool {
        for popup in views().compactMap({ $0 as? NSPopUpButton }) where popup.isEnabled {
            guard let item = popup.itemArray.first(where: { $0.title == title }) else { continue }
            popup.select(item)
            guard let action = popup.action else { return true }
            return NSApp.sendAction(action, to: popup.target, from: popup)
        }
        return false
    }

    /// 窗口自己画的样子，连标题栏
    private static func shot(_ path: String) -> Bool {
        guard let view = windows().first?.contentView?.superview,
              let picture = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return false }
        view.cacheDisplay(in: view.bounds, to: picture)
        // 提示框的底是系统现合成的毛玻璃，画不进来：垫上同一套颜色的窗口底色，字才看得见
        let whole = NSImage(size: view.bounds.size, flipped: false) { all in
            view.effectiveAppearance.performAsCurrentDrawingAppearance {
                NSColor.windowBackgroundColor.setFill()
                all.fill()
                picture.draw(in: all, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
            }
            return true
        }
        guard let tiff = whole.tiffRepresentation, let flat = NSBitmapImageRep(data: tiff) else { return false }
        return (try? flat.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: path))) != nil
    }
}
