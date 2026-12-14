// Keainie.app 里「用 Windows 程序打开文件…」用（B61c，ADR 0109）：拼 keainie open <文件> --with <程序> 的参数、
// 确认框的文字。界面在 main.swift。MIT。
import Foundation

enum OpenWith {
    /// 能用来打开文件的：exe 和环境里的快捷方式（和 keainie open --with 一致，ADR 0107）
    static let programExtensions = ["exe", "lnk"]

    static func isProgram(_ url: URL) -> Bool {
        programExtensions.contains(url.pathExtension.lowercased())
    }

    /// 先预览：只看会用哪个环境、哪个文件夹会映射成盘符，不改任何东西
    static func previewArguments(document: URL, program: URL) -> [String] {
        ["open", document.path, "--with", program.path, "--dry-run", "--json"]
    }

    /// 交给 Job 的额外参数（Job 自己加 open --events <文件>）
    static func jobExtra(program: URL) -> [String] {
        ["--with", program.path]
    }

    /// 选程序时先打开的文件夹：环境都在 KEAINIE_HOME（默认 ~/.keainie）的 envs 里，装好的程序在各个环境的 drive_c 里
    static func envsFolder(environment: [String: String], home: URL) -> URL {
        if let h = environment["KEAINIE_HOME"], h.hasPrefix("/") {
            return URL(fileURLWithPath: h).appendingPathComponent("envs")
        }
        return home.appendingPathComponent(".keainie/envs")
    }

    /// 确认框的标题和说明。`plan` 是 keainie open --dry-run --json 的输出；`downloaded`：程序带着从网上下载的标记
    static func confirmation(plan: [String: Any], document: URL, program: URL, downloaded: Bool) -> (
        title: String, info: String
    ) {
        let env = plan["env"] as? String ?? ""
        let name = program.lastPathComponent
        var info =
            plan["env_state"] as? String == "create"
            ? tr("openwith.new_env", env, name) : tr("openwith.in_env", env, name)
        for n in plan["notes"] as? [String] ?? [] {
            info += "\n" + tr("openwith.note", n)
        }
        // 和双击下载的程序一样：只对第一次用的程序提醒（decide 里同样的规则）
        if downloaded && plan["reason"] as? String == "new" {
            info += "\n" + tr("openwith.downloaded", name)
        }
        return (tr("openwith.title", name, document.lastPathComponent), info)
    }
}
