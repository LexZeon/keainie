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
        Texts.keainieHome(environment: environment, home: home).appendingPathComponent("envs")
    }

    /// 确认框的标题和说明。`plan` 是 keainie open --dry-run --json 的输出；`downloaded`：程序带着从网上下载的标记。
    ///
    /// 关键事实不跟着语言文件走（B118，ADR 0302）：用户的语言文件可以合法地把句子改成别的意思（占位符对得上就收），
    /// 所以说明开头固定三行——程序、环境（新建的标出来）、要打开的文件，值从计划里取、每行一样，语言文件只管前面的标签；
    /// 语言文件里的字都去掉换行，伪造不出一行事实；下载的提醒前面有固定的 ⚠︎。
    static func confirmation(plan: [String: Any], document: URL, program: URL, downloaded: Bool, texts: Texts = .shared) -> (
        title: String, info: String
    ) {
        func say(_ key: String, _ args: String...) -> String {
            texts.text(key, args).replacingOccurrences(of: "\r", with: " ").replacingOccurrences(of: "\n", with: " ")
        }
        let env = plan["env"] as? String ?? ""
        let name = program.lastPathComponent
        let creating = plan["env_state"] as? String == "create"
        func fact(_ key: String, _ value: String) -> String {
            let label = say(key)
            return label + Texts.isolated(one(value), in: label)
        }
        var facts = [
            fact("openwith.fact.program", name),
            fact("openwith.fact.env", env) + (creating ? say("openwith.fact.new") : ""),
            fact("openwith.fact.document", document.lastPathComponent),
        ]
        facts.append(creating ? say("openwith.new_env", env, name) : say("openwith.in_env", env, name))
        for n in plan["notes"] as? [String] ?? [] {
            facts.append(say("openwith.note", n))
        }
        // 和双击下载的程序一样：只对第一次用的程序提醒（decide 里同样的规则）
        if downloaded && plan["reason"] as? String == "new" {
            facts.append("⚠︎ " + say("openwith.downloaded", name))
        }
        return (say("openwith.title", name, document.lastPathComponent), facts.joined(separator: "\n"))
    }

    /// 事实的值也不许带换行（文件名里可以有）：换成空格，一样占一行
    static func one(_ value: String) -> String {
        value.replacingOccurrences(of: "\r", with: " ").replacingOccurrences(of: "\n", with: " ")
    }
}
