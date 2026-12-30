// 「已装的程序」：读图标清单、卸载以前说清楚会没什么；选运行时（ADR 0320）
import Foundation

@main struct Tests {
    static func main() {
        let json = """
        [{"name":"7-Zip File Manager","env":"7-Zip","program":"x","app":"/Users/a/Applications/Keainie/7-Zip File Manager.app","icon":true},
         {"name":"帮助","env":"7-Zip","program":"y","app":"/Users/a/Applications/Keainie/帮助.app","icon":false},
         {"name":"别的","env":"别的","program":"x","app":"/Users/a/Applications/Keainie/别的.app"},
         {"name":"没有环境","app":"/x.app"}, {"name":"空的环境","env":"","app":"/x.app"}, {"name":"相对路径","env":"e","app":"x.app"}]
        """
        let all = InstalledProgram.read(json)
        precondition(all.map(\.name) == ["7-Zip File Manager", "帮助", "别的"])
        precondition(InstalledProgram.read("").isEmpty && InstalledProgram.read("{}").isEmpty)
        let question = all[0].uninstallQuestion(among: all)
        precondition(question.title.contains("7-Zip File Manager"))
        precondition(question.info.contains("「7-Zip」") && question.info.contains("帮助") && !question.info.contains("别的"))
        precondition(!all[2].uninstallQuestion(among: all).info.contains("\n"), "没有别的图标时不提")
        precondition(all[0].uninstallArguments(force: false) == ["env", "delete", "7-Zip", "--launchers"])
        precondition(all[0].uninstallArguments(force: true) == ["env", "delete", "7-Zip", "--launchers", "--force"])

        let list = #"{"runtimes":[{"id":"wine-a","kind":"wine"},{"id":"own","kind":"base"},{"id":"own2","kind":"base"}]}"#
        let none = RuntimeOptions(list: list, chosen: #"{"runtime":null,"default":"wine-a"}"#)
        precondition(none.options.map(\.id) == ["default", "own", "own2"] && none.selected == 0)
        precondition(RuntimeOptions(list: list, chosen: #"{"runtime":"own2"}"#).selected == 2)
        precondition(RuntimeOptions(list: list, chosen: #"{"runtime":"gone"}"#).selected == 0)
        precondition(RuntimeOptions(list: "", chosen: "").options.count == 1)
        let pending = #"{"runtimes":[{"id":"own","kind":"base"},{"id":"w","kind":"wine"}],"incomplete_addons":["own","w","gone"]}"#
        let resume = RuntimeOptions(list: pending, chosen: #"{"runtime":"own"}"#)
        precondition(resume.selected == 1 && resume.options.count == 3)
        precondition(resume.options[1].commands == [["runtime", "use", "own"]])
        precondition(resume.options[2].commands == [["runtime", "addons", "own"]])
        // 没装的排在最后，选了才下；没说多大的不列
        let more = #"{"runtimes":[{"id":"own","kind":"base"}],"available":[{"id":"new","kind":"base","size_bytes":73465004},{"id":"odd"}]}"#
        let get = RuntimeOptions(list: more, chosen: #"{"runtime":"own"}"#)
        precondition(get.options[2].commands == [["runtime", "install", "new"], ["runtime", "use", "new"]])
        precondition(get.options.map(\.id) == ["default", "own", "new"] && get.options.map(\.missing) == [false, false, true] && get.selected == 1)
        // ADR 0395：空、坏和部分可读的清单严格分开，失败的进程即使有输出也不算读成功。
        precondition(CLIList((0, "[]", "")).rows?.isEmpty == true)
        precondition(CLIList((0, "{}", "")).problem != nil)
        precondition(CLIList((1, "[]", "错误：拒绝")).problem == "拒绝")
        let partial = CLIList((0, #"{"envs":[{"name":"a"}],"problems":["bad"]}"#, ""), key: "envs")
        precondition(partial.problem == "bad" && partial.rows?.count == 1)
        let ok: CLIList.Reply = (0, #"{"runtime":null}"#, "")
        let installed: CLIList.Reply = (0, list, "")
        precondition(RuntimeOptions.checked(list: installed, chosen: ok).problem == nil)
        precondition(RuntimeOptions.checked(list: installed, chosen: (0, #"{"runtime":"wine-a"}"#, "")).problem == nil)
        precondition(RuntimeOptions.checked(list: installed, chosen: (-1, "", "helper")).helperMissing)
        precondition(RuntimeOptions.checked(list: installed, chosen: (0, "{}", "")).choice == nil)
        precondition(RuntimeOptions.checked(list: (1, list, "bad"), chosen: ok).problem == "bad")
        precondition(RuntimeOptions.checked(list: installed, chosen: (0, #"{"runtime":"gone"}"#, "")).problem != nil)
        print("ok")
    }
}
