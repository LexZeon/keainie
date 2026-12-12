// swiftc apps/macos/{OpenWith,tests/open-with}.swift -o "$TMPDIR/open-with"
import Foundation

@main
enum OpenWithTests {
    static func check(_ ok: Bool, _ what: String) {
        if !ok {
            FileHandle.standardError.write(Data("失败：\(what)\n".utf8))
            exit(1)
        }
    }

    static func main() {
        let doc = URL(fileURLWithPath: "/Users/someone/Documents/存档 1/a b & c.sav")
        let exe = URL(fileURLWithPath: "/Users/someone/.keainie/envs/game/prefix/drive_c/Game/Editor.EXE")

        // 只有 exe 和快捷方式能用来打开文件（和 keainie open --with 一致）
        check(OpenWith.isProgram(exe), "大写的 .EXE 也是程序")
        check(OpenWith.isProgram(URL(fileURLWithPath: "/e/G.lnk")), ".lnk 是程序")
        check(!OpenWith.isProgram(URL(fileURLWithPath: "/e/setup.msi")), ".msi 不能用来打开文件")
        check(!OpenWith.isProgram(doc), "存档不是程序")

        // 先预览（不改任何东西），再交给 Job：Job 自己加 open --events <文件>
        check(
            OpenWith.previewArguments(document: doc, program: exe)
                == ["open", doc.path, "--with", exe.path, "--dry-run", "--json"],
            "预览的参数：\(OpenWith.previewArguments(document: doc, program: exe))")
        check(OpenWith.jobExtra(program: exe) == ["--with", exe.path], "Job 的额外参数")

        // 选程序时先打开环境所在的文件夹
        let home = URL(fileURLWithPath: "/Users/someone")
        check(OpenWith.envsFolder(environment: [:], home: home).path == "/Users/someone/.keainie/envs", "默认 ~/.keainie/envs")
        check(
            OpenWith.envsFolder(environment: ["KEAINIE_HOME": "/Volumes/G/k"], home: home).path == "/Volumes/G/k/envs",
            "设了 KEAINIE_HOME 用它")
        check(
            OpenWith.envsFolder(environment: ["KEAINIE_HOME": "rel"], home: home).path == "/Users/someone/.keainie/envs",
            "KEAINIE_HOME 不是完整路径时不用")

        // 确认框：已有环境；提醒原样列出（命令行写了哪个文件夹会映射成盘符）
        let note = "会把 \(doc.path) 交给这个程序：它所在的文件夹 /Users/someone/Documents/存档 1 映射成环境 game 的一个盘符"
        let existing: [String: Any] = ["env": "game", "env_state": "existing", "reason": "inside-env", "notes": [note]]
        let c = OpenWith.confirmation(plan: existing, document: doc, program: exe, downloaded: false)
        check(c.title == "用「Editor.EXE」打开「a b & c.sav」？", "标题：\(c.title)")
        check(c.info.contains("在环境「game」里运行") && c.info.contains("！" + note), "说明：\(c.info)")
        check(!c.info.contains("网上下载"), "不是下载的程序不提醒")

        // 新程序、从网上下载的：说会新建环境，提醒 Wine 不是安全沙盒
        let fresh: [String: Any] = ["env": "editor", "env_state": "create", "reason": "new", "notes": []]
        let d = OpenWith.confirmation(plan: fresh, document: doc, program: exe, downloaded: true)
        check(d.info.contains("新建环境「editor」"), "新建环境：\(d.info)")
        check(d.info.contains("网上下载") && d.info.contains("不是安全沙盒"), "下载的程序提醒：\(d.info)")
        // 以前打开过的程序（不是新程序）就算带着下载标记也不再提醒
        let before: [String: Any] = ["env": "editor", "env_state": "existing", "reason": "opened-before"]
        check(!OpenWith.confirmation(plan: before, document: doc, program: exe, downloaded: true).info.contains("网上下载"), "以前打开过的不再提醒")
        print("ok")
    }
}
