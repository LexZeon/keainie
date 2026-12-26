// Keainie.app（MIT；B50b，ADR 0051）：在访达里双击 exe，或者把 exe 拖到 Dock 里的图标上，就用 `keainie open` 运行它。
//
// 这里只是一个外壳：选环境、装运行时、启动程序都是 `keainie open` 做的，命令行、MCP、双击的行为都一样。
// 流程：先 `keainie open <exe> --dry-run --json` 看打算怎么做（不能打开的直接说明原因）；从网上下载的程序
// 第一次打开前请用户确认；然后 `keainie open <exe>`，窗口里显示进度，程序启动后窗口收起，出错时再弹出来。
// 注册表文件 .reg 先列出会改什么、导入到哪个环境，用户点「导入」才带 --yes 导入（ADR 0061）。

import Foundation

/// 当前行只保留最后 limit 个字节。满后就地覆盖最旧字节，连续收到短片段也不必反复搬动整行。
private struct PendingOutputLine {
    let limit: Int
    private var bytes: [UInt8] = []
    private var head = 0
    private var clipped = false
    var isEmpty: Bool { bytes.isEmpty }

    init(limit: Int) { self.limit = max(1, limit) }

    mutating func append(_ part: Data) {
        if part.count >= limit {
            clipped = clipped || !bytes.isEmpty || part.count > limit
            bytes.removeAll(keepingCapacity: true)
            bytes.append(contentsOf: part.suffix(limit))
            head = 0
            return
        }
        let free = min(limit - bytes.count, part.count)
        bytes.append(contentsOf: part.prefix(free))
        for byte in part.dropFirst(free) {
            bytes[head] = byte
            head = (head + 1) % limit
            clipped = true
        }
    }

    mutating func finish() -> (text: String, clipped: Bool) {
        let ordered = head == 0 ? bytes : Array(bytes[head...] + bytes[..<head])
        // 截在 UTF-8 字符中间时从下一个字符显示。普通的非法字节沿用 String(decoding:) 的替代字符。
        let skip = clipped ? ordered.prefix(3).prefix(while: { $0 & 0xc0 == 0x80 }).count : 0
        let result = (String(decoding: ordered.dropFirst(skip), as: UTF8.self), clipped)
        bytes.removeAll(keepingCapacity: true)
        head = 0
        clipped = false
        return result
    }
}

/// 只在主队列处理信号。空数据表示 EOF，退出和 EOF 谁先到都可以。
struct JobOutput {
    enum Signal {
        case data(Data), exited(Int32), timeout
    }

    enum Action: Equatable {
        case show(String), launched, launchersCreated([String]), waitForEOF, finish(Int32)
    }

    private var pending: PendingOutputLine
    init(lineByteLimit: Int = 64 * 1024) { pending = PendingOutputLine(limit: lineByteLimit) }

    private var status: Int32?
    private var eof = false
    private var finished = false

    mutating func receive(_ signal: Signal) -> [Action] {
        guard !finished else { return [] }
        switch signal {
        case .data(let data):
            guard !eof else { return [] }
            if !data.isEmpty { return consume(data) }
            eof = true
        case .exited(let code):
            guard status == nil else { return [] }
            status = code
            if !eof { return [.waitForEOF] }
        case .timeout:
            guard status != nil else { return [] }
        }

        // EOF 时就显示残行；退出先到且写端一直没关时，在超时处做同样的处理。
        var actions: [Action] = []
        if !pending.isEmpty {
            var shown = ""
            finishLine(actions: &actions, shown: &shown)
            if !shown.isEmpty { actions.append(.show(shown)) }
        }
        if let status {
            finished = true
            actions.append(.finish(status))
        }
        return actions
    }

    private mutating func consume(_ data: Data) -> [Action] {
        var actions: [Action] = []
        var shown = ""
        var start = data.startIndex
        while let newline = data[start...].firstIndex(of: 0x0A) {
            pending.append(data[start..<newline])
            finishLine(actions: &actions, shown: &shown)
            start = data.index(after: newline)
        }
        pending.append(data[start...])
        if !shown.isEmpty { actions.append(.show(shown)) }
        return actions
    }

    private mutating func finishLine(actions: inout [Action], shown: inout String) {
        let line = pending.finish()
        if line.clipped {
            shown += tr("run.clipped") + line.text + "\n"
        } else if let event = event(line.text) {
            if event["event"] as? String == "launched" { actions.append(.launched) }
            // 安装包装好后建了 Mac 启动器（ADR 0103）：几个一起报，位置得是绝对路径才认
            if event["event"] as? String == "launcher_created" {
                let apps = event["apps"] as? [String] ?? [event["app"] as? String].compactMap { $0 }
                let whole = apps.filter { $0.hasPrefix("/") }
                if !whole.isEmpty { actions.append(.launchersCreated(whole)) }
            }
        } else {
            shown += line.text + "\n"
        }
    }

    /// `{"event":"…", …}` 这样的一行返回整个对象，别的行返回 nil。
    private func event(_ line: String) -> [String: Any]? {
        let t = line.trimmingCharacters(in: .whitespaces)
        guard t.hasPrefix("{"), let obj = try? JSONSerialization.jsonObject(with: Data(t.utf8)) as? [String: Any],
            obj["event"] is String
        else { return nil }
        return obj
    }
}

#if JOB_OUTPUT_TEST
testJobOutput()
#else
import AppKit
import Darwin
import UniformTypeIdentifiers

let exeType = UTType("com.microsoft.windows-executable") ?? UTType(importedAs: "com.microsoft.windows-executable", conformingTo: .executable)
/// 「选择程序…」里能选的类型（和 Info.plist 里声明的一样）。
let openableTypes = [exeType] + ["msi", "msp", "bat", "cmd", "vbs", "lnk", "chm", "iso", "zip", "7z", "rar", "reg"].compactMap { UTType(filenameExtension: $0) }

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
        return (-1, "", tr("cli.start_failed", cliURL().path, error.localizedDescription))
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

/// keainie 的错误信息去掉开头的「错误：」（命令行的报错开头也在语言文件里，哪种语言的都认）。
func cleanError(_ s: String) -> String {
    Texts.shared.withoutErrorPrefix(s)
}

/// 打开一个程序：一个窗口，里面是 `keainie open` 的输出。
final class Job: NSObject, NSWindowDelegate {
    let url: URL
    let window: NSWindow
    let text: NSTextView
    let process = Process()
    weak var app: AppDelegate?
    private var output = JobOutput()
    var launched = false
    var failed = false
    /// 程序的窗口出来过
    private var appeared = false
    /// 给它装的程序建了图标
    private var created = false
    /// 认得出是安装包
    private let installer: Bool
    /// 加在 `keainie open <文件>` 后面的参数（.reg 的 --yes --env）。
    let extra: [String]
    /// 成功后窗口不收起（导入 .reg 这类没有程序窗口的，留着结果给人看）。
    let keepOpen: Bool

    init(url: URL, app: AppDelegate, extra: [String] = [], keepOpen: Bool = false, installer: Bool = false) {
        self.url = url
        self.installer = installer
        self.app = app
        self.extra = extra
        self.keepOpen = keepOpen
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
        let container = NSView(frame: window.contentView!.bounds)
        container.addSubview(scroll)
        window.contentView = container
        self.scroll = scroll
        super.init()
        window.delegate = self
        window.center()
        // 程序、环境和提醒由 keainie open 自己打印
    }

    private var scroll: NSScrollView?

    /// 失败了：底部加一个「生成诊断报告…」按钮，开 issue 不用开终端（B63）
    func showDiagnoseButton() {
        guard let container = window.contentView, let scroll, scroll.frame.minY == 0 else { return }
        let bar: CGFloat = 44
        scroll.frame = NSRect(x: 0, y: bar, width: container.bounds.width, height: container.bounds.height - bar)
        let b = NSButton(title: tr("common.diagnose"), target: app, action: #selector(AppDelegate.makeDiagnose))
        b.bezelStyle = .rounded
        b.sizeToFit()
        b.frame.origin = NSPoint(x: container.bounds.width - b.frame.width - 12, y: 8)
        b.autoresizingMask = [.minXMargin, .maxYMargin]
        container.addSubview(b)
    }

    func append(_ s: String) {
        let attrs: [NSAttributedString.Key: Any] = [
            .font: NSFont.monospacedSystemFont(ofSize: 11, weight: .regular), .foregroundColor: NSColor.textColor,
        ]
        if let storage = text.textStorage {
            ProgressText.append(s, to: storage, attributes: attrs)
        }
        text.scrollToEndOfDocument(nil)
    }

    func start() {
        before = windowOwners()
        append(tr("open.opening", url.lastPathComponent) + "\n")
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        process.executableURL = cliURL()
        // --events：程序启动后 keainie 另外输出一行 {"event":"launched",…}（ADR 0079）
        process.arguments = ["open", "--events", url.path] + extra
        process.standardInput = FileHandle.nullDevice
        let pipe = Pipe()
        process.standardOutput = pipe
        process.standardError = pipe
        pipe.fileHandleForReading.readabilityHandler = { [weak self] h in
            let d = h.availableData
            if d.isEmpty {
                h.readabilityHandler = nil
            }
            DispatchQueue.main.async { self?.receive(.data(d)) }
        }
        process.terminationHandler = { [weak self] p in
            let status = p.terminationStatus
            DispatchQueue.main.async { self?.receive(.exited(status)) }
        }
        do {
            try process.run()
        } catch {
            pipe.fileHandleForReading.readabilityHandler = nil
            append(tr("cli.start_failed", cliURL().path, error.localizedDescription) + "\n")
            receive(.data(Data()))
            receive(.exited(-1))
        }
    }

    private func receive(_ signal: JobOutput.Signal) {
        for action in output.receive(signal) {
            switch action {
            case .show(let message):
                append(message)
            case .launched:
                programLaunched()
            case .launchersCreated(let paths):
                created = true
                app?.launchersCreated(paths.map { URL(fileURLWithPath: $0) })
            case .waitForEOF:
                // 子进程可能仍持有写端。只在 CLI 退出后限时等，正常 EOF 不延迟。
                DispatchQueue.main.asyncAfter(deadline: .now() + 2) { [weak self] in
                    self?.receive(.timeout)
                }
            case .finish(let status):
                // 继承写端的子进程仍可写出，继续排空管道直到 EOF。
                ended(status)
            }
        }
    }

    /// 开始以前屏幕上就有窗口的进程
    private var before: Set<pid_t> = []

    func programLaunched() {
        if !launched {
            launched = true
            // 程序的窗口出来了，进度窗口才收起来：中间不留一段什么都看不到的。一直没有窗口的（命令行程序）过一阵也收。
            // 出错时会再弹出来
            hideWhenShown(until: Date().addingTimeInterval(20))
        }
    }

    private func hideWhenShown(until: Date) {
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { [weak self] in
            guard let self, !self.failed, self.window.isVisible else { return }
            self.appeared = !windowOwners().isSubset(of: self.before)
            guard self.appeared || Date() > until else { return self.hideWhenShown(until: until) }
            self.window.orderOut(nil)
            self.app?.checkQuit()
        }
    }

    func ended(_ status: Int32) {
        if status == 0 {
            if !keepOpen {
                window.orderOut(nil)
            }
        } else if created {
            // 图标都建好了，刚说过「装好了」：别接着说没成
            window.orderOut(nil)
        } else if appeared, installer {
            // 安装包开得了、中途关了：多半是用户自己点的取消，别拿一窗日志吓人。认不出是安装包的不能这么说，那可能是游戏崩了
            failed = true
            window.orderOut(nil)
            app?.alert(tr("run.installer_closed", url.lastPathComponent), tr("run.installer_closed_info"), offerDiagnose: true)
        } else {
            failed = true
            append("\n" + tr("run.failed", "\(status)") + "\n")
            append(tr("run.report_hint", tr("common.diagnose")) + "\n")
            showDiagnoseButton()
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

/// Keainie 建的启动器（Info.plist 里有 KeainieEnv，ADR 0055）。按住 Option 双击启动器时，启动器把自己交给 Keainie.app（ADR 0077）。
struct LauncherInfo {
    let url: URL
    let name: String
    let env: String

    init?(_ url: URL) {
        guard url.pathExtension == "app",
              let info = NSDictionary(contentsOf: url.appendingPathComponent("Contents/Info.plist")) as? [String: Any],
              let env = info["KeainieEnv"] as? String
        else { return nil }
        self.url = url
        self.env = env
        name = (info["CFBundleDisplayName"] as? String) ?? url.deletingPathExtension().lastPathComponent
    }
}

/// 启动设置（B78，ADR 0077）：先看、先改环境的清晰度、界面缩放、图形、Windows 任务栏、手柄和键盘（B86），再启动。
/// 改动用 `keainie env set` 写进环境（只传改了的项），然后照常打开启动器。
final class LauncherSettings: NSObject, NSWindowDelegate {
    static let backends: [(String, String)] = [
        ("auto", tr("settings.graphics_auto")), ("dxmt", tr("settings.graphics_dxmt")), ("wined3d", tr("settings.graphics_wined3d")),
        ("keainie-d3d12", tr("settings.graphics_keainie_d3d12")),
    ]

    let launcher: LauncherInfo
    weak var owner: AppDelegate?
    let window: NSWindow
    let clarity = NSPopUpButton()
    let scale = NSPopUpButton()
    let graphics = NSPopUpButton()
    let shell = NSButton(checkboxWithTitle: tr("settings.shell"), target: nil, action: nil)
    let gamepad = NSPopUpButton()
    let optionAlt = NSButton(checkboxWithTitle: tr("settings.option_alt"), target: nil, action: nil)
    let commandCtrl = NSButton(checkboxWithTitle: tr("settings.command_ctrl"), target: nil, action: nil)
    let note = NSTextField(wrappingLabelWithString: tr("settings.reading"))
    let start = NSButton(title: tr("settings.start"), target: nil, action: nil)
    let cancel = NSButton(title: tr("common.cancel"), target: nil, action: nil)
    var closed = false
    var current: [String: Any] = [:]
    var shellSupported = false

    init(_ launcher: LauncherInfo, owner: AppDelegate) {
        self.launcher = launcher
        self.owner = owner
        window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 580, height: 460), styleMask: [.titled, .closable],
            backing: .buffered, defer: false)
        super.init()
        window.title = tr("settings.title", launcher.name)
        window.isReleasedWhenClosed = false
        window.delegate = self
        let view = window.contentView!
        // 弹出按钮给 420 宽：最长的一条在 macOS 15 上要 407（那上面按钮的边框比 macOS 27 宽 56）。tests/language-files.swift 每种语言都量
        func row(_ title: String, _ control: NSView, _ y: CGFloat) {
            let label = NSTextField(labelWithString: title)
            label.alignment = .right
            label.frame = NSRect(x: 20, y: y + 4, width: 100, height: 20)
            control.frame = NSRect(x: 130, y: y, width: 420, height: 28)
            view.addSubview(label)
            view.addSubview(control)
        }
        clarity.addItems(withTitles: [tr("settings.clarity_sharp"), tr("settings.clarity_smooth")])
        clarity.target = self
        clarity.action = #selector(clarityChanged)
        // 自己写的 D3D12 跟着应用发；从源码构建时没装 mingw-w64 就没带，不列出来让人选了才报错
        let ownD3D12 = Bundle.main.url(forResource: "d3d12", withExtension: "dll", subdirectory: "d3d12/x86_64-windows") != nil
        for (value, title) in Self.backends where value != "keainie-d3d12" || ownD3D12 {
            graphics.addItem(withTitle: title)
            graphics.lastItem?.representedObject = value
        }
        gamepad.addItem(withTitle: tr("settings.gamepad_xinput"))
        gamepad.addItem(withTitle: tr("settings.gamepad_raw"))
        row(tr("settings.clarity"), clarity, 400)
        row(tr("settings.scale"), scale, 360)
        row(tr("settings.graphics"), graphics, 320)
        shell.frame = NSRect(x: 130, y: 284, width: 420, height: 24)
        view.addSubview(shell)
        row(tr("settings.gamepad"), gamepad, 240)
        let keyboard = NSTextField(labelWithString: tr("settings.keyboard"))
        keyboard.alignment = .right
        keyboard.frame = NSRect(x: 20, y: 206, width: 100, height: 20)
        view.addSubview(keyboard)
        optionAlt.frame = NSRect(x: 130, y: 204, width: 420, height: 24)
        commandCtrl.frame = NSRect(x: 130, y: 178, width: 420, height: 24)
        view.addSubview(optionAlt)
        view.addSubview(commandCtrl)
        note.textColor = .secondaryLabelColor
        note.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        note.frame = NSRect(x: 20, y: 64, width: 540, height: 100)
        view.addSubview(note)
        cancel.frame = NSRect(x: 350, y: 18, width: 100, height: 32)
        cancel.keyEquivalent = "\u{1b}"
        cancel.target = self
        cancel.action = #selector(close)
        start.frame = NSRect(x: 460, y: 18, width: 100, height: 32)
        start.keyEquivalent = "\r"
        start.target = self
        start.action = #selector(launch)
        start.isEnabled = false
        view.addSubview(cancel)
        view.addSubview(start)
        window.center()
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        load()
    }

    /// 读环境现在的设置和运行时支持什么（在后台线程跑 keainie）。
    func load() {
        let env = launcher.env
        DispatchQueue.global().async {
            let envs = runCLI(["env", "list", "--json"])
            let runtimes = runCLI(["runtime", "list", "--json"])
            DispatchQueue.main.async {
                guard !self.closed else { return }
                let list = (try? JSONSerialization.jsonObject(with: Data(envs.1.utf8))) as? [String: Any]
                guard let cfg = (list?["envs"] as? [[String: Any]])?.first(where: { $0["name"] as? String == env }) else {
                    self.owner?.alert(tr("settings.env_missing", env), tr("settings.env_missing_info"))
                    self.close()
                    return
                }
                let rts = ((try? JSONSerialization.jsonObject(with: Data(runtimes.1.utf8))) as? [String: Any])?["runtimes"]
                let rt = (rts as? [[String: Any]])?.first(where: { $0["id"] as? String == cfg["runtime"] as? String })
                self.shellSupported = (rt?["features"] as? [String: Any])?["shell_taskbar"] as? Bool ?? false
                self.show(cfg)
                // Keainie 自己写的运行时还不认这些设置：变灰，写明白（ADR 0320）
                if rt?["kind"] as? String == "base" {
                    let all: [NSControl] = [self.clarity, self.scale, self.graphics, self.shell, self.gamepad, self.optionAlt, self.commandCtrl]
                    all.forEach { $0.isEnabled = false }
                    self.note.stringValue = tr("settings.note_base", self.launcher.env)
                }
            }
        }
    }

    func show(_ cfg: [String: Any]) {
        current = cfg
        clarity.selectItem(at: (cfg["retina"] as? Bool ?? true) ? 0 : 1)
        let scaleOptions = LauncherScale(currentDPI: cfg["dpi"] as? Int ?? 96)
        scale.removeAllItems()
        for dpi in scaleOptions.dpis {
            scale.addItem(withTitle: scaleOptions.title(for: dpi))
            scale.lastItem?.representedObject = dpi
        }
        scale.selectItem(at: scaleOptions.selected)
        let g = cfg["graphics"] as? String ?? "auto"
        if let item = graphics.itemArray.first(where: { ($0.representedObject as? String) == g }) {
            graphics.select(item)
        } else {
            // 保留用户设过的其他后端。
            graphics.addItem(withTitle: g)
            graphics.lastItem?.representedObject = g
            graphics.select(graphics.lastItem)
        }
        shell.state = (cfg["shell"] as? Bool ?? false) ? .on : .off
        shell.isEnabled = shellSupported
        gamepad.selectItem(at: (cfg["gamepad_raw"] as? Bool ?? false) ? 1 : 0)
        optionAlt.state = (cfg["option_alt"] as? Bool ?? false) ? .on : .off
        commandCtrl.state = (cfg["command_ctrl"] as? Bool ?? false) ? .on : .off
        if !shellSupported {
            shell.title = tr("settings.shell_needs_k5")
        }
        note.stringValue = tr("settings.note", launcher.env)
        start.isEnabled = true
    }

    /// 换清晰度时，界面缩放还是原来的默认值（清楚 200%、流畅 100%）就跟着换，字和 Mac 上一样大（ADR 0036）；
    /// 用户自己调过的缩放不动。
    @objc func clarityChanged() {
        let retina = clarity.indexOfSelectedItem == 0
        let (from, to) = retina ? (96, 192) : (192, 96)
        if scale.selectedItem?.representedObject as? Int == from,
           let item = scale.itemArray.first(where: { $0.representedObject as? Int == to }) {
            scale.select(item)
        }
    }

    /// 只把改了的项交给 `keainie env set`（SettingsChoice.swift）。
    func changes() -> [String]? {
        guard clarity.indexOfSelectedItem >= 0, gamepad.indexOfSelectedItem >= 0,
              let dpi = scale.selectedItem?.representedObject as? Int,
              let g = graphics.selectedItem?.representedObject as? String else { return nil }
        var choice = SettingsChoice(current: current, shellSupported: shellSupported)
        choice.retina = clarity.indexOfSelectedItem == 0
        choice.dpi = dpi
        choice.graphics = g
        choice.shell = shell.state == .on
        choice.gamepadRaw = gamepad.indexOfSelectedItem == 1
        choice.optionAlt = optionAlt.state == .on
        choice.commandCtrl = commandCtrl.state == .on
        return choice.envSetArgs(current: current)
    }

    @objc func launch() {
        guard let args = changes() else {
            owner?.alert(tr("settings.not_ready"), tr("settings.not_ready_info"))
            return
        }
        start.isEnabled = false
        let env = launcher.env
        DispatchQueue.global().async {
            let r = args.isEmpty ? (0, "", "") : runCLI(["env", "set", env] + args)
            DispatchQueue.main.async {
                guard !self.closed else { return }
                if r.0 != 0 {
                    self.owner?.alert(tr("settings.not_changed"), cleanError(r.2.isEmpty ? r.1 : r.2))
                    self.start.isEnabled = true
                    return
                }
                // 照常打开启动器（这时没按着 Option，就是快速启动）
                NSWorkspace.shared.openApplication(at: self.launcher.url, configuration: NSWorkspace.OpenConfiguration()) {
                    _, error in
                    if let error {
                        DispatchQueue.main.async { self.owner?.alert(tr("settings.launch_failed", self.launcher.name), error.localizedDescription) }
                    }
                }
                self.close()
            }
        }
    }

    @objc func close() {
        window.close()
    }

    func windowWillClose(_ notification: Notification) {
        closed = true
        DispatchQueue.main.async { self.owner?.settingsClosed(self) }
    }
}

/// 屏幕上有平常窗口的进程，不算自己。只看是谁的、多大，不用录屏的授权
func windowOwners() -> Set<pid_t> {
    let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
    return Set(all.compactMap { window in
        guard let owner = window[kCGWindowOwnerPID as String] as? pid_t, owner != getpid(),
              window[kCGWindowLayer as String] as? Int == 0 else { return nil }
        return owner
    })
}

final class AppDelegate: NSObject, NSApplicationDelegate, NSWindowDelegate {
    var jobs: [Job] = []
    var pending = 0
    var gotFiles = false
    var welcome: NSWindow?
    var installed: InstalledWindow?
    var runtimeChoice: RuntimeChoice?
    var settings: [LauncherSettings] = []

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
            guard url.isFileURL else {
                alert(tr("open.not_file"), tr("open.not_file_info"))
                continue
            }
            // 按住 Option 双击启动器：先看启动设置（ADR 0077）
            if let launcher = LauncherInfo(url) {
                settings.append(LauncherSettings(launcher, owner: self))
            } else {
                prepare(url)
            }
        }
        checkQuit()
    }

    func settingsClosed(_ s: LauncherSettings) {
        settings.removeAll { $0 === s }
        checkQuit()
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
            alert(tr("open.failed", name), cleanError(r.2.isEmpty ? r.1 : r.2), offerDiagnose: true)
            checkQuit()
            return
        }
        if plan["kind"] as? String == "reg" {
            confirmReg(url, plan)
            return
        }
        if plan["reason"] as? String == "new" && isQuarantined(url) {
            let a = NSAlert()
            a.messageText = tr("open.downloaded", name)
            a.informativeText = tr("open.downloaded_info", plan["env"] as? String ?? "")
            a.addButton(withTitle: tr("common.open"))
            a.addButton(withTitle: tr("common.cancel"))
            NSApp.activate(ignoringOtherApps: true)
            if a.runModal() != .alertFirstButtonReturn {
                checkQuit()
                return
            }
        }
        // 安装包：装好后为新装的程序建 Mac 启动器（只在能认出唯一一个新窗口程序时建，ADR 0103）
        let job = Job(
            url: url, app: self, extra: plan["installer"] as? Bool == true ? ["--create-launcher"] : [],
            installer: plan["recognized_installer"] as? Bool == true)
        jobs.append(job)
        job.start()
    }

    /// .reg：列出会改什么，选好环境，用户点「导入」才导入。
    func confirmReg(_ url: URL, _ plan: [String: Any]) {
        let reg = plan["registry"] as? [String: Any] ?? [:]
        let n = { (k: String) in reg[k] as? Int ?? 0 }
        var env = plan["env"] as? String ?? ""
        // 有看不懂的行：Wine 导入时可能照样执行，预览里看不到会改什么，不给导入按钮，也不用选环境（ADR 0062）
        let blocked = !(reg["bad_lines"] as? [Int] ?? []).isEmpty
        var names: [String] = []
        if env.isEmpty && !blocked {
            let r = runCLI(["env", "list", "--json"])
            let list = (try? JSONSerialization.jsonObject(with: Data(r.1.utf8))) as? [String: Any]
            names = (list?["envs"] as? [[String: Any]] ?? []).compactMap { $0["name"] as? String }
            if names.isEmpty {
                alert(tr("reg.no_env", url.lastPathComponent), tr("reg.no_env_info"))
                checkQuit()
                return
            }
        }
        var info = tr("reg.counts", "\(n("keys"))", "\(n("values"))", "\(n("deleted_keys"))", "\(n("deleted_values"))")
        let reason = ["inside-env": tr("reg.reason_inside"), "near-program": tr("reg.reason_near")][plan["reason"] as? String ?? ""]
        if !blocked {
            info += "\n" + (env.isEmpty ? tr("reg.pick_env_below") : reason.map { tr("reg.into_env_because", env, $0) } ?? tr("reg.into_env", env))
        }
        for w in (reg["warnings"] as? [String] ?? []) + (plan["notes"] as? [String] ?? []) {
            info += "\n" + tr("reg.warning", w)
        }
        if isQuarantined(url) {
            info += "\n" + tr("reg.warning", tr("reg.downloaded"))
        }
        // 逐条改动放在能滚动的框里；环境没定时上面加一个选择框
        var details = (reg["lines"] as? [String] ?? []).joined(separator: "\n")
        if let more = reg["more"] as? Int, more > 0 {
            details += "\n" + tr("reg.more", "\(more)")
        }
        let width: CGFloat = 520
        let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: width, height: 180))
        scroll.hasVerticalScroller = true
        scroll.borderType = .bezelBorder
        let text = NSTextView(frame: scroll.bounds)
        text.isEditable = false
        text.font = NSFont.monospacedSystemFont(ofSize: 11, weight: .regular)
        text.string = details
        text.autoresizingMask = [.width]
        scroll.documentView = text
        var popup: NSPopUpButton?
        let accessory: NSView
        if names.isEmpty {
            accessory = scroll
        } else {
            // 不预选：默认选中第一个环境的话，顺手点「导入」就导进了不相干的环境
            let p = NSPopUpButton(frame: NSRect(x: 0, y: 188, width: 260, height: 26))
            p.addItem(withTitle: tr("reg.pick_env"))
            p.addItems(withTitles: names)
            popup = p
            accessory = NSView(frame: NSRect(x: 0, y: 0, width: width, height: 216))
            accessory.addSubview(scroll)
            accessory.addSubview(p)
        }
        let a = NSAlert()
        a.messageText = tr("reg.confirm", url.lastPathComponent)
        a.informativeText = info
        a.accessoryView = accessory
        if blocked {
            a.messageText = tr("reg.unreadable", url.lastPathComponent)
            a.alertStyle = .warning
            a.addButton(withTitle: tr("common.ok"))
            NSApp.activate(ignoringOtherApps: true)
            a.runModal()
            checkQuit()
            return
        }
        guard let sha = reg["sha256"] as? String, !sha.isEmpty else {
            alert(tr("reg.cant_import", url.lastPathComponent), tr("reg.no_sha"))
            checkQuit()
            return
        }
        a.addButton(withTitle: tr("reg.import"))
        a.addButton(withTitle: tr("common.cancel"))
        if !(reg["warnings"] as? [String] ?? []).isEmpty {
            // 有要特别注意的改动：回车键是「取消」，要导入得点按钮
            a.alertStyle = .warning
            a.buttons[0].keyEquivalent = ""
            a.buttons[1].keyEquivalent = "\r"
        }
        NSApp.activate(ignoringOtherApps: true)
        if a.runModal() != .alertFirstButtonReturn {
            checkQuit()
            return
        }
        if let popup {
            guard popup.indexOfSelectedItem > 0, let chosen = popup.titleOfSelectedItem else {
                alert(tr("reg.not_imported", url.lastPathComponent), tr("reg.no_env_chosen"))
                checkQuit()
                return
            }
            env = chosen
        }
        // 明确带上用户看到的环境和内容（sha256）：导入时不再自己找环境；文件在预览之后被换了就不导入
        let job = Job(url: url, app: self, extra: ["--yes", "--env", env, "--expect-sha256", sha], keepOpen: true)
        jobs.append(job)
        job.start()
    }

    /// 安装包装好、建了 Mac 启动器：告诉用户在哪（ADR 0103）
    func launchersCreated(_ apps: [URL]) {
        pending += 1
        defer {
            pending -= 1
            DispatchQueue.main.async { self.checkQuit() }
        }
        let a = NSAlert()
        let names = apps.map { $0.deletingPathExtension().lastPathComponent }
        a.messageText = tr("installed.title", names.joined(separator: tr("open.list_separator")))
        a.informativeText = tr("installed.info", apps[0].deletingLastPathComponent().path)
        if apps.count == 1 {
            a.icon = NSWorkspace.shared.icon(forFile: apps[0].path)
        }
        a.addButton(withTitle: tr("installed.show"))
        a.addButton(withTitle: tr("common.ok"))
        NSApp.activate(ignoringOtherApps: true)
        if a.runModal() == .alertFirstButtonReturn {
            NSWorkspace.shared.activateFileViewerSelecting(apps)
        }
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

    /// offerDiagnose：出错的提示多一个「生成诊断报告…」按钮（B63）
    func alert(_ title: String, _ detail: String, offerDiagnose: Bool = false) {
        let a = NSAlert()
        a.messageText = title
        a.informativeText = detail
        a.alertStyle = .warning
        a.addButton(withTitle: tr("common.ok"))
        if offerDiagnose {
            a.addButton(withTitle: tr("common.diagnose"))
        }
        NSApp.activate(ignoringOtherApps: true)
        if a.runModal() == .alertSecondButtonReturn {
            makeDiagnose()
        }
    }

    // MARK: 诊断报告（B63）

    var diagnosing = false

    /// 在后台跑 `keainie diagnose --json`，写好后在访达里选中报告，说明怎么附到 issue。
    @objc func makeDiagnose() {
        guard !diagnosing else { return }
        diagnosing = true
        pending += 1
        DispatchQueue.global().async {
            let r = runCLI(["diagnose", "--json"])
            DispatchQueue.main.async {
                self.diagnosing = false
                self.pending -= 1
                self.diagnoseDone(r)
                self.checkQuit()
            }
        }
    }

    func diagnoseDone(_ r: (Int32, String, String)) {
        guard r.0 == 0, let report = DiagnoseReport(json: r.1) else {
            alert(tr("diagnose.failed"), cleanError(r.2.isEmpty ? r.1 : r.2))
            return
        }
        NSWorkspace.shared.activateFileViewerSelecting([report.file])
        let a = NSAlert()
        a.messageText = tr("diagnose.done")
        a.informativeText = report.advice
        a.addButton(withTitle: tr("diagnose.open_issue"))
        a.addButton(withTitle: tr("common.ok"))
        NSApp.activate(ignoringOtherApps: true)
        if a.runModal() == .alertFirstButtonReturn {
            NSWorkspace.shared.open(DiagnoseReport.issueURL)
        }
    }

    // MARK: 说明窗口

    func showWelcome() {
        let w = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 540, height: 350), styleMask: [.titled, .closable],
            backing: .buffered, defer: false)
        w.title = "Keainie"
        w.isReleasedWhenClosed = false
        let label = NSTextField(wrappingLabelWithString: "")
        let current = NSWorkspace.shared.urlForApplication(toOpen: exeType)
        let isUs = current.map { $0.standardizedFileURL == Bundle.main.bundleURL.standardizedFileURL } ?? false
        var s = tr("welcome.how") + "\n\n"
        if isUs {
            s += tr("welcome.default_is_us")
        } else {
            s += tr("welcome.default_is", current?.deletingPathExtension().lastPathComponent ?? tr("welcome.no_program"))
        }
        label.stringValue = s
        label.frame = NSRect(x: 20, y: 150, width: 500, height: 180)
        let pick = NSButton(title: tr("welcome.pick"), target: self, action: #selector(pickFile))
        pick.frame = NSRect(x: 20, y: 20, width: 140, height: 32)
        pick.keyEquivalent = "\r"
        w.contentView!.addSubview(label)
        w.contentView!.addSubview(pick)
        if !isUs {
            let def = NSButton(title: tr("welcome.make_default"), target: self, action: #selector(makeDefault))
            def.frame = NSRect(x: 170, y: 20, width: 190, height: 32)
            w.contentView!.addSubview(def)
        }
        // 用着有问题：生成诊断报告附到 issue 上，不用开终端（B63）
        let diag = NSButton(title: tr("common.diagnose"), target: self, action: #selector(makeDiagnose))
        diag.frame = NSRect(x: 370, y: 20, width: 150, height: 32)
        w.contentView!.addSubview(diag)
        // 用环境里的 Windows 程序打开 Mac 上的文件：存档、模组、文档（B61c，ADR 0109）
        let with = NSButton(title: tr("welcome.open_with"), target: self, action: #selector(pickOpenWith))
        with.frame = NSRect(x: 20, y: 60, width: 220, height: 32)
        w.contentView!.addSubview(with)
        let programs = NSButton(title: tr("welcome.installed"), target: self, action: #selector(showInstalled))
        programs.frame = NSRect(x: 250, y: 60, width: 160, height: 32)
        w.contentView!.addSubview(programs)
        let choice = RuntimeChoice(owner: self)
        choice.label.frame = NSRect(x: 26, y: 110, width: 150, height: 20)
        choice.popup.frame = NSRect(x: 180, y: 104, width: 340, height: 28)
        w.contentView!.addSubview(choice.label)
        w.contentView!.addSubview(choice.popup)
        runtimeChoice = choice
        w.delegate = self
        w.center()
        w.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        welcome = w
    }

    func windowWillClose(_ notification: Notification) {
        DispatchQueue.main.async { self.checkQuit() }
    }

    @objc func showInstalled() {
        if let installed, installed.window.isVisible {
            installed.window.makeKeyAndOrderFront(nil)
            installed.reload()
        } else {
            installed = InstalledWindow(owner: self)
        }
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

    /// 先选 Mac 上的文件，再选用哪个 Windows 程序打开（B61c，ADR 0109）
    @objc func pickOpenWith() {
        let doc = NSOpenPanel()
        doc.message = tr("openwith.pick_document")
        doc.prompt = tr("openwith.next")
        doc.allowsMultipleSelection = false
        doc.canChooseDirectories = false
        guard doc.runModal() == .OK, let document = doc.url else { return }
        let prog = NSOpenPanel()
        prog.message = tr("openwith.pick_program", document.lastPathComponent)
        prog.prompt = tr("common.open")
        prog.allowsMultipleSelection = false
        prog.allowedContentTypes = [exeType] + OpenWith.programExtensions.compactMap { UTType(filenameExtension: $0) }
        let envs = OpenWith.envsFolder(
            environment: ProcessInfo.processInfo.environment, home: FileManager.default.homeDirectoryForCurrentUser)
        if FileManager.default.fileExists(atPath: envs.path) {
            prog.directoryURL = envs
        }
        guard prog.runModal() == .OK, let program = prog.url else { return }
        guard OpenWith.isProgram(program) else {
            alert(tr("openwith.not_program", program.lastPathComponent), tr("openwith.not_program_info"))
            return
        }
        welcome?.orderOut(nil)
        pending += 1
        DispatchQueue.global().async {
            let r = runCLI(OpenWith.previewArguments(document: document, program: program))
            DispatchQueue.main.async {
                self.pending -= 1
                self.decideOpenWith(document, program, r)
            }
        }
    }

    /// 预览成功：说清用哪个环境、哪个文件夹会映射成盘符，用户点「打开」才运行
    func decideOpenWith(_ document: URL, _ program: URL, _ r: (Int32, String, String)) {
        guard r.0 == 0, let plan = (try? JSONSerialization.jsonObject(with: Data(r.1.utf8))) as? [String: Any] else {
            alert(
                tr("openwith.failed", program.lastPathComponent, document.lastPathComponent),
                cleanError(r.2.isEmpty ? r.1 : r.2), offerDiagnose: true)
            checkQuit()
            return
        }
        let c = OpenWith.confirmation(
            plan: plan, document: document, program: program, downloaded: isQuarantined(program))
        let a = NSAlert()
        a.messageText = c.title
        a.informativeText = c.info
        a.addButton(withTitle: tr("common.open"))
        a.addButton(withTitle: tr("common.cancel"))
        NSApp.activate(ignoringOtherApps: true)
        guard a.runModal() == .alertFirstButtonReturn else {
            checkQuit()
            return
        }
        let job = Job(url: document, app: self, extra: OpenWith.jobExtra(program: program))
        jobs.append(job)
        job.start()
    }

    /// 由用户点按钮触发；系统可能弹窗请用户确认。
    @objc func makeDefault() {
        NSWorkspace.shared.setDefaultApplication(at: Bundle.main.bundleURL, toOpen: exeType) { error in
            DispatchQueue.main.async {
                if let error {
                    self.alert(tr("welcome.make_default_failed"), error.localizedDescription)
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
AppScript.start()
app.run()
#endif
