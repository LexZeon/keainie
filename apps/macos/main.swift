// Keainie.app（MIT；B50b，ADR 0051）：在访达里双击 exe，或者把 exe 拖到 Dock 里的图标上，就用 `keainie open` 运行它。
//
// 这里只是一个外壳：选环境、装运行时、启动程序都是 `keainie open` 做的，命令行、MCP、双击的行为都一样。
// 流程：先 `keainie open <exe> --dry-run --json` 看打算怎么做（不能打开的直接说明原因）；从网上下载的程序
// 第一次打开前请用户确认；然后 `keainie open <exe>`，窗口里显示进度，程序启动后窗口收起，出错时再弹出来。

import AppKit
import Darwin
import UniformTypeIdentifiers

let exeType = UTType("com.microsoft.windows-executable")!
/// 「选择程序…」里能选的类型（和 Info.plist 里声明的一样）。
let openableTypes = [exeType] + ["msi", "msp", "bat", "cmd", "lnk", "chm", "iso", "zip", "7z", "rar"].compactMap { UTType(filenameExtension: $0) }

/// 包里自带的 keainie 命令行（Contents/Helpers/keainie）。开发时可以用环境变量 KEAINIE_CLI 指定别的。
func cliURL() -> URL {
    if let p = ProcessInfo.processInfo.environment["KEAINIE_CLI"], !p.isEmpty {
        return URL(fileURLWithPath: p)
    }
    return Bundle.main.bundleURL.appendingPathComponent("Contents/Helpers/keainie")
}

/// 运行 keainie 等它结束，返回退出码、标准输出、标准错误。在后台线程里调用。
func runCLI(_ args: [String]) -> (Int32, String, String) {
    let p = Process()
    p.executableURL = cliURL()
    p.arguments = args
    let out = Pipe()
    let err = Pipe()
    p.standardOutput = out
    p.standardError = err
    p.standardInput = FileHandle.nullDevice
    do {
        try p.run()
    } catch {
        return (-1, "", "启动 \(cliURL().path) 失败：\(error.localizedDescription)")
    }
    // 两个管道同时读，免得一边写满了卡住
    var errData = Data()
    let group = DispatchGroup()
    group.enter()
    DispatchQueue.global().async {
        errData = err.fileHandleForReading.readDataToEndOfFile()
        group.leave()
    }
    let outData = out.fileHandleForReading.readDataToEndOfFile()
    group.wait()
    p.waitUntilExit()
    return (p.terminationStatus, String(decoding: outData, as: UTF8.self), String(decoding: errData, as: UTF8.self))
}

/// 文件带着「从网上下载」的标记（浏览器、聊天软件下载的文件都有）。
func isQuarantined(_ url: URL) -> Bool {
    url.withUnsafeFileSystemRepresentation { path in
        guard let path else { return false }
        return getxattr(path, "com.apple.quarantine", nil, 0, 0, 0) >= 0
    }
}

/// keainie 的错误信息去掉开头的「错误：」。
func cleanError(_ s: String) -> String {
    let t = s.trimmingCharacters(in: .whitespacesAndNewlines)
    return t.hasPrefix("错误：") ? String(t.dropFirst(3)) : t
}

/// 打开一个程序：一个窗口，里面是 `keainie open` 的输出。
final class Job: NSObject, NSWindowDelegate {
    let url: URL
    let window: NSWindow
    let text: NSTextView
    let process = Process()
    weak var app: AppDelegate?
    var buffer = Data()
    var launched = false
    var failed = false

    init(url: URL, app: AppDelegate) {
        self.url = url
        self.app = app
        window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 560, height: 300),
            styleMask: [.titled, .closable, .miniaturizable, .resizable], backing: .buffered, defer: false)
        window.title = "Keainie：\(url.lastPathComponent)"
        window.isReleasedWhenClosed = false
        let scroll = NSScrollView(frame: window.contentView!.bounds)
        scroll.autoresizingMask = [.width, .height]
        scroll.hasVerticalScroller = true
        text = NSTextView(frame: scroll.bounds)
        text.isEditable = false
        text.autoresizingMask = [.width]
        text.textContainerInset = NSSize(width: 8, height: 8)
        scroll.documentView = text
        window.contentView = scroll
        super.init()
        window.delegate = self
        window.center()
        // 程序、环境和提醒由 keainie open 自己打印
    }

    func append(_ s: String) {
        let attrs: [NSAttributedString.Key: Any] = [
            .font: NSFont.monospacedSystemFont(ofSize: 11, weight: .regular), .foregroundColor: NSColor.textColor,
        ]
        text.textStorage?.append(NSAttributedString(string: s, attributes: attrs))
        text.scrollToEndOfDocument(nil)
    }

    func start() {
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        process.executableURL = cliURL()
        process.arguments = ["open", url.path]
        process.standardInput = FileHandle.nullDevice
        let pipe = Pipe()
        process.standardOutput = pipe
        process.standardError = pipe
        pipe.fileHandleForReading.readabilityHandler = { [weak self] h in
            let d = h.availableData
            if d.isEmpty {
                h.readabilityHandler = nil
            }
            DispatchQueue.main.async { self?.received(d) }
        }
        process.terminationHandler = { [weak self] p in
            let status = p.terminationStatus
            // 等管道里剩下的输出读完再收尾
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { self?.ended(status) }
        }
        do {
            try process.run()
        } catch {
            append("启动 \(cliURL().path) 失败：\(error.localizedDescription)\n")
            ended(-1)
        }
    }

    /// 按行显示（一次收到的数据可能把一个汉字切成两半）。
    func received(_ d: Data) {
        buffer.append(d)
        guard let nl = buffer.lastIndex(of: 0x0A) else { return }
        let line = String(decoding: buffer[...nl], as: UTF8.self)
        buffer.removeSubrange(...nl)
        append(line)
        if !launched && line.contains("已启动（") {
            launched = true
            // 程序的窗口出来了，进度窗口收起来；出错时会再弹出来
            DispatchQueue.main.asyncAfter(deadline: .now() + 2) { [weak self] in
                guard let self, !self.failed else { return }
                self.window.orderOut(nil)
                self.app?.checkQuit()
            }
        }
    }

    func ended(_ status: Int32) {
        if !buffer.isEmpty {
            append(String(decoding: buffer, as: UTF8.self) + "\n")
            buffer.removeAll()
        }
        if status == 0 {
            window.orderOut(nil)
        } else {
            failed = true
            append("\n没有正常结束（退出码 \(status)）。上面是 keainie 的输出，日志的位置也在里面。\n")
            window.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
            NSSound.beep()
        }
        app?.jobEnded(self)
    }

    func windowWillClose(_ notification: Notification) {
        // 关掉窗口不停止程序；程序结束、窗口也都关了时 Keainie 才退出
        DispatchQueue.main.async { self.app?.checkQuit() }
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate, NSWindowDelegate {
    var jobs: [Job] = []
    var pending = 0
    var gotFiles = false
    var welcome: NSWindow?

    func applicationDidFinishLaunching(_ notification: Notification) {
        // 直接打开 Keainie.app（没带文件）时显示说明窗口
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) {
            if !self.gotFiles {
                self.showWelcome()
            }
        }
    }

    func application(_ sender: NSApplication, open urls: [URL]) {
        gotFiles = true
        for url in urls {
            prepare(url)
        }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        false
    }

    func prepare(_ url: URL) {
        pending += 1
        DispatchQueue.global().async {
            let r = runCLI(["open", url.path, "--dry-run", "--json"])
            DispatchQueue.main.async {
                self.pending -= 1
                self.decide(url, r)
            }
        }
    }

    func decide(_ url: URL, _ r: (Int32, String, String)) {
        let name = url.lastPathComponent
        guard r.0 == 0, let plan = (try? JSONSerialization.jsonObject(with: Data(r.1.utf8))) as? [String: Any] else {
            alert("没法打开「\(name)」", cleanError(r.2.isEmpty ? r.1 : r.2))
            checkQuit()
            return
        }
        if plan["reason"] as? String == "new" && isQuarantined(url) {
            let a = NSAlert()
            a.messageText = "「\(name)」是从网上下载的"
            a.informativeText =
                "Keainie 会新建环境「\(plan["env"] as? String ?? "")」来运行它。Wine 不是安全沙盒："
                + "Windows 程序能读写你 Mac 上的文件。只打开你信任、来源正规的程序。"
            a.addButton(withTitle: "打开")
            a.addButton(withTitle: "取消")
            NSApp.activate(ignoringOtherApps: true)
            if a.runModal() != .alertFirstButtonReturn {
                checkQuit()
                return
            }
        }
        let job = Job(url: url, app: self)
        jobs.append(job)
        job.start()
    }

    func jobEnded(_ job: Job) {
        jobs.removeAll { $0 === job }
        checkQuit()
    }

    /// 没有在跑的程序、没有在准备的、也没有看得见的窗口时退出。
    func checkQuit() {
        if jobs.isEmpty && pending == 0 && !NSApp.windows.contains(where: { $0.isVisible }) {
            NSApp.terminate(nil)
        }
    }

    func alert(_ title: String, _ detail: String) {
        let a = NSAlert()
        a.messageText = title
        a.informativeText = detail
        a.alertStyle = .warning
        NSApp.activate(ignoringOtherApps: true)
        a.runModal()
    }

    // MARK: 说明窗口

    func showWelcome() {
        let w = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 480, height: 230), styleMask: [.titled, .closable],
            backing: .buffered, defer: false)
        w.title = "Keainie"
        w.isReleasedWhenClosed = false
        let label = NSTextField(wrappingLabelWithString: "")
        let current = NSWorkspace.shared.urlForApplication(toOpen: exeType)
        let isUs = current.map { $0.standardizedFileURL == Bundle.main.bundleURL.standardizedFileURL } ?? false
        var s = "在访达里双击 Windows 程序（.exe）、安装包（.msi）或批处理（.bat），或者把它拖到 Dock 里的 Keainie 图标上，"
            + "就会在 Keainie 的环境里运行。\n\n"
        if isUs {
            s += "现在双击 exe 用的就是 Keainie。"
        } else {
            let name = current?.deletingPathExtension().lastPathComponent ?? "没有程序"
            s += "现在双击 exe 用的是：\(name)。点「让 Keainie 打开 exe」改成 Keainie（系统可能会请你确认）。"
        }
        label.stringValue = s
        label.frame = NSRect(x: 20, y: 70, width: 440, height: 140)
        let pick = NSButton(title: "选择程序…", target: self, action: #selector(pickFile))
        pick.frame = NSRect(x: 20, y: 20, width: 140, height: 32)
        pick.keyEquivalent = "\r"
        w.contentView!.addSubview(label)
        w.contentView!.addSubview(pick)
        if !isUs {
            let def = NSButton(title: "让 Keainie 打开 exe", target: self, action: #selector(makeDefault))
            def.frame = NSRect(x: 170, y: 20, width: 190, height: 32)
            w.contentView!.addSubview(def)
        }
        w.delegate = self
        w.center()
        w.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        welcome = w
    }

    func windowWillClose(_ notification: Notification) {
        DispatchQueue.main.async { self.checkQuit() }
    }

    @objc func pickFile() {
        let p = NSOpenPanel()
        p.allowedContentTypes = openableTypes
        p.allowsMultipleSelection = false
        if p.runModal() == .OK, let url = p.url {
            welcome?.orderOut(nil)
            prepare(url)
        }
    }

    /// 由用户点按钮触发；系统可能弹窗请用户确认。
    @objc func makeDefault() {
        NSWorkspace.shared.setDefaultApplication(at: Bundle.main.bundleURL, toOpen: exeType) { error in
            DispatchQueue.main.async {
                if let error {
                    self.alert("没有改成 Keainie", error.localizedDescription)
                } else {
                    self.welcome?.close()
                    self.showWelcome()
                }
            }
        }
    }
}

let app = NSApplication.shared
let delegate = AppDelegate()
app.delegate = delegate
app.setActivationPolicy(.regular)
app.run()
