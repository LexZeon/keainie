// 装好的 Windows 程序（ADR 0320）：说明窗口里点「已装的程序…」列出来，可以打开、卸载。
// 一个环境里装的东西是一起的，卸载就是把整个环境移到废纸篓，这个环境的图标也一起收走；先把会没的都列给用户看。
import Foundation

/// `keainie launcher list --json` 里的一个图标
struct InstalledProgram: Equatable {
    let name: String
    let env: String
    let app: URL

    /// 读不懂的那几个跳过
    static func read(_ json: String) -> [InstalledProgram] {
        let list = (try? JSONSerialization.jsonObject(with: Data(json.utf8))) as? [[String: Any]] ?? []
        return list.compactMap { one in
            guard let name = one["name"] as? String, let env = one["env"] as? String, let app = one["app"] as? String,
                  !env.isEmpty, app.hasPrefix("/") else { return nil }
            return InstalledProgram(name: name, env: env, app: URL(fileURLWithPath: app))
        }
    }

    /// 卸载以前说清楚：哪个环境、还有哪些图标会一起没
    func uninstallQuestion(among all: [InstalledProgram]) -> (title: String, info: String) {
        let others = all.filter { $0.env == env && $0 != self }.map(\.name)
        var info = tr("installed.uninstall_info", env)
        if !others.isEmpty {
            info += "\n" + tr("installed.uninstall_others", others.joined(separator: tr("open.list_separator")))
        }
        return (tr("installed.uninstall_title", name), info)
    }

    /// `force`：用户答了强行结束
    func uninstallArguments(force: Bool) -> [String] { ["env", "delete", env, "--launchers"] + (force ? ["--force"] : []) }
}

/// `keainie env delete` 说有程序不走、什么都没动时的退出码（main.rs 的 CAN_FORCE）：由用户定要不要强行结束
let canForce: Int32 = 3

#if canImport(AppKit) && !INSTALLED_TEST
import AppKit

final class InstalledWindow: NSObject, NSWindowDelegate, NSTableViewDataSource, NSTableViewDelegate {
    weak var owner: AppDelegate?
    let window: NSWindow
    private let table = NSTableView()
    private let open = NSButton(title: tr("common.open"), target: nil, action: nil)
    private let uninstall = NSButton(title: tr("installed.uninstall"), target: nil, action: nil)
    private let empty = NSTextField(wrappingLabelWithString: "")
    /// 正在等程序走：它可能正弹着「存不存」
    private let waiting = NSTextField(wrappingLabelWithString: "")
    private var programs: [InstalledProgram] = []

    init(owner: AppDelegate) {
        self.owner = owner
        window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 520, height: 380),
            styleMask: [.titled, .closable, .miniaturizable, .resizable], backing: .buffered, defer: false)
        super.init()
        window.title = tr("installed.window")
        window.isReleasedWhenClosed = false
        window.delegate = self
        window.contentMinSize = NSSize(width: 420, height: 240)
        let view = window.contentView!
        let scroll = NSScrollView(frame: NSRect(x: 20, y: 64, width: 480, height: 296))
        scroll.autoresizingMask = [.width, .height]
        scroll.hasVerticalScroller = true
        scroll.borderType = .bezelBorder
        for (id, title, width) in [("name", tr("installed.column_name"), 280.0), ("env", tr("installed.column_env"), 170.0)] {
            let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier(id))
            column.title = title
            column.width = width
            table.addTableColumn(column)
        }
        table.rowHeight = 32
        table.dataSource = self
        table.delegate = self
        table.target = self
        table.doubleAction = #selector(openSelected)
        table.setAccessibilityLabel(tr("installed.window"))
        scroll.documentView = table
        view.addSubview(scroll)
        empty.stringValue = tr("installed.none")
        empty.textColor = .secondaryLabelColor
        empty.frame = NSRect(x: 40, y: 180, width: 440, height: 60)
        empty.alignment = .center
        empty.autoresizingMask = [.width, .minYMargin, .maxYMargin]
        empty.isHidden = true
        view.addSubview(empty)
        uninstall.frame = NSRect(x: 20, y: 18, width: 140, height: 32)
        uninstall.target = self
        uninstall.action = #selector(uninstallSelected)
        open.frame = NSRect(x: 380, y: 18, width: 120, height: 32)
        open.autoresizingMask = [.minXMargin]
        open.keyEquivalent = "\r"
        open.target = self
        open.action = #selector(openSelected)
        view.addSubview(uninstall)
        view.addSubview(open)
        waiting.frame = NSRect(x: 168, y: 16, width: 204, height: 34)
        waiting.autoresizingMask = [.width]
        waiting.font = .systemFont(ofSize: 11)
        waiting.textColor = .secondaryLabelColor
        waiting.maximumNumberOfLines = 2
        waiting.isHidden = true
        view.addSubview(waiting)
        window.center()
        window.makeKeyAndOrderFront(nil)
        reload()
    }

    func reload() {
        open.isEnabled = false
        uninstall.isEnabled = false
        DispatchQueue.global().async {
            let r = runCLI(["launcher", "list", "--json"])
            DispatchQueue.main.async {
                self.programs = InstalledProgram.read(r.1)
                self.empty.isHidden = !self.programs.isEmpty
                self.table.reloadData()
            }
        }
    }

    private var selected: InstalledProgram? {
        programs.indices.contains(table.selectedRow) ? programs[table.selectedRow] : nil
    }

    func numberOfRows(in tableView: NSTableView) -> Int { programs.count }

    func tableView(_ tableView: NSTableView, viewFor column: NSTableColumn?, row: Int) -> NSView? {
        let program = programs[row]
        let isName = column?.identifier.rawValue == "name"
        let label = NSTextField(labelWithString: isName ? program.name : program.env)
        label.lineBreakMode = .byTruncatingTail
        label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        let stack = NSStackView(views: [label])
        if isName {
            let icon = NSImageView(image: NSWorkspace.shared.icon(forFile: program.app.path))
            icon.widthAnchor.constraint(equalToConstant: 24).isActive = true
            icon.heightAnchor.constraint(equalToConstant: 24).isActive = true
            stack.insertArrangedSubview(icon, at: 0)
        }
        // 两栏都上下居中
        let cell = NSTableCellView()
        stack.translatesAutoresizingMaskIntoConstraints = false
        cell.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: cell.leadingAnchor),
            stack.trailingAnchor.constraint(lessThanOrEqualTo: cell.trailingAnchor),
            stack.centerYAnchor.constraint(equalTo: cell.centerYAnchor),
        ])
        return cell
    }

    func tableViewSelectionDidChange(_ notification: Notification) {
        open.isEnabled = selected != nil
        uninstall.isEnabled = selected != nil
    }

    @objc func openSelected() {
        guard let program = selected else { return }
        NSWorkspace.shared.openApplication(at: program.app, configuration: NSWorkspace.OpenConfiguration()) { _, error in
            guard let error else { return }
            DispatchQueue.main.async { self.owner?.alert(tr("settings.launch_failed", program.name), error.localizedDescription) }
        }
    }

    @objc func uninstallSelected() {
        guard let program = selected else { return }
        let question = program.uninstallQuestion(among: programs)
        let a = NSAlert()
        a.messageText = question.title
        a.informativeText = question.info
        a.alertStyle = .warning
        a.addButton(withTitle: tr("installed.uninstall_do"))
        a.addButton(withTitle: tr("common.cancel"))
        // 回车键是「取消」：要卸载得点按钮
        a.buttons[0].keyEquivalent = ""
        a.buttons[1].keyEquivalent = "\r"
        guard a.runModal() == .alertFirstButtonReturn else { return }
        remove(program, force: false)
    }

    /// 不理人的程序要不要强行结束：平常是不要，点得到按钮才算（没存的会丢）
    private func askToForce(_ program: InstalledProgram, _ why: String) -> Bool {
        let a = NSAlert()
        a.messageText = tr("installed.still_open", program.name)
        a.informativeText = why
        a.alertStyle = .warning
        a.addButton(withTitle: tr("installed.keep"))
        a.addButton(withTitle: tr("installed.force"))
        a.buttons[0].keyEquivalent = "\r"
        a.buttons[1].keyEquivalent = ""
        a.window.defaultButtonCell = a.buttons[0].cell as? NSButtonCell
        return a.runModal() == .alertSecondButtonReturn
    }

    private func remove(_ program: InstalledProgram, force: Bool) {
        open.isEnabled = false
        uninstall.isEnabled = false
        waiting.stringValue = tr("installed.uninstalling", program.name)
        waiting.isHidden = false
        owner?.pending += 1
        // 程序可能正开着：环境停的时候会先问它们要不要存盘，用户答多久等多久，它们都走了才动文件
        DispatchQueue.global().async {
            let r = runCLI(program.uninstallArguments(force: force))
            DispatchQueue.main.async {
                self.owner?.pending -= 1
                self.waiting.isHidden = true
                if r.0 == canForce && !force {
                    if self.askToForce(program, cleanError(r.2)) {
                        self.remove(program, force: true)
                        return
                    }
                } else if r.0 != 0 {
                    self.owner?.alert(tr("installed.uninstall_failed", program.name), cleanError(r.2.isEmpty ? r.1 : r.2))
                }
                self.reload()
                self.owner?.checkQuit()
            }
        }
    }

    func windowWillClose(_ notification: Notification) {
        DispatchQueue.main.async { self.owner?.checkQuit() }
    }
}

/// 说明窗口里选新建的环境用哪个运行时。只有默认的那一个可用时不显示
final class RuntimeChoice: NSObject {
    let popup = NSPopUpButton()
    let label = NSTextField(labelWithString: tr("welcome.runtime"))
    weak var owner: AppDelegate?

    init(owner: AppDelegate) {
        self.owner = owner
        super.init()
        popup.isHidden = true
        label.isHidden = true
        popup.target = self
        popup.action = #selector(changed)
        DispatchQueue.global().async {
            let choice = RuntimeOptions(list: runCLI(["runtime", "list", "--json"]).1, chosen: runCLI(["runtime", "use", "--json"]).1)
            DispatchQueue.main.async { self.show(choice) }
        }
    }

    private func show(_ choice: RuntimeOptions) {
        guard choice.options.count > 1 else { return }
        popup.removeAllItems()
        for option in choice.options {
            popup.addItem(withTitle: option.title)
            popup.lastItem?.representedObject = option
        }
        popup.selectItem(at: choice.selected)
        popup.isHidden = false
        label.isHidden = false
    }

    @objc func changed() {
        guard let option = popup.selectedItem?.representedObject as? RuntimeOptions.Option else { return }
        popup.isEnabled = false
        // 换到底座的要先备一遍（几秒），没装的先下：说一声，灰着的不像是坏了。下着的时候关了窗口，App 等它下完再退
        label.stringValue = tr(option.missing ? "welcome.runtime_getting" : "welcome.runtime_preparing")
        owner?.pending += 1
        DispatchQueue.global().async {
            var r = option.missing ? runCLI(["runtime", "install", option.id]) : (0, "", "")
            if r.0 == 0 { r = runCLI(["runtime", "use", option.id]) }
            // 装好了的下回不用再下；没成的，菜单退回真选着的那一个
            let now = RuntimeOptions(list: runCLI(["runtime", "list", "--json"]).1, chosen: runCLI(["runtime", "use", "--json"]).1)
            DispatchQueue.main.async {
                self.owner?.pending -= 1
                self.popup.isEnabled = true
                self.label.stringValue = tr("welcome.runtime")
                self.show(now)
                if r.0 != 0 {
                    self.owner?.alert(tr("welcome.runtime_failed"), cleanError(r.2.isEmpty ? r.1 : r.2))
                }
                self.owner?.checkQuit()
            }
        }
    }
}
#endif

/// 能选的运行时：头一个是默认的，后面是装着的、Keainie 自己写的（`kind` 是 `base`），再后面是还没装、可以下来试的
struct RuntimeOptions {
    struct Option: Equatable {
        let id: String
        let title: String
        /// 还没装，选了才下
        var missing = false
    }
    let options: [Option]
    let selected: Int

    init(list: String, chosen: String) {
        func object(_ json: String) -> [String: Any] {
            (try? JSONSerialization.jsonObject(with: Data(json.utf8))) as? [String: Any] ?? [:]
        }
        let ours = (object(list)["runtimes"] as? [[String: Any]] ?? []).filter { $0["kind"] as? String == "base" }
        let options = [Option(id: "default", title: tr("welcome.runtime_default"))]
            + ours.compactMap { $0["id"] as? String }.map { Option(id: $0, title: tr("welcome.runtime_base", $0)) }
            + (object(list)["available"] as? [[String: Any]] ?? []).compactMap { pin in
                guard let id = pin["id"] as? String, let bytes = pin["size_bytes"] as? Int else { return nil }
                return Option(id: id, title: tr("welcome.runtime_get", id, String(bytes >> 20)), missing: true)
            }
        self.options = options
        let id = object(chosen)["runtime"] as? String
        selected = options.firstIndex { $0.id == id } ?? 0
    }
}
