// swiftc apps/macos/{SettingsChoice,tests/settings-changes}.swift -o "$TMPDIR/settings-changes"
import Foundation

@main
enum SettingsChoiceTests {
    static func check(_ actual: [String], _ expected: [String], _ what: String) {
        if actual != expected {
            FileHandle.standardError.write(Data("\(what)：应为 \(expected)，得到 \(actual)\n".utf8))
            exit(1)
        }
    }

    static func main() {
        // env list --json 里一个环境的样子（只列用得到的键）
        let current: [String: Any] = [
            "retina": true, "dpi": 192, "graphics": "auto", "shell": false,
            "gamepad_raw": false, "option_alt": false, "command_ctrl": false,
        ]
        let same = SettingsChoice(current: current, shellSupported: true)
        check(same.envSetArgs(current: current), [], "什么都没改")

        var c = same
        c.gamepadRaw = true
        check(c.envSetArgs(current: current), ["--gamepad", "raw"], "手柄改成原样")
        c.gamepadRaw = false
        c.optionAlt = true
        c.commandCtrl = true
        check(c.envSetArgs(current: current), ["--option-alt", "on", "--command-ctrl", "on"], "两个键盘映射打开")

        // 图形换成我们自己写的 D3D12，再换回来
        var g = same
        g.graphics = "keainie-d3d12"
        check(g.envSetArgs(current: current), ["--graphics", "keainie-d3d12"], "图形换成自己写的 D3D12")
        g.graphics = "auto"
        check(g.envSetArgs(current: current), [], "图形换回来")

        // 原来开着的，关掉要传 off / xinput
        let on: [String: Any] = current.merging(["gamepad_raw": true, "option_alt": true, "command_ctrl": true]) { $1 }
        var off = SettingsChoice(current: on, shellSupported: true)
        check(off.envSetArgs(current: on), [], "读进来的就是原值")
        off.gamepadRaw = false
        off.optionAlt = false
        off.commandCtrl = false
        check(
            off.envSetArgs(current: on), ["--gamepad", "xinput", "--option-alt", "off", "--command-ctrl", "off"],
            "关掉原来开着的")

        // 原有四项照旧
        var old = same
        old.retina = false
        old.dpi = 96
        old.graphics = "dxmt"
        old.shell = true
        check(
            old.envSetArgs(current: current), ["--retina", "off", "--dpi", "96", "--graphics", "dxmt", "--shell", "on"],
            "原有四项")

        // 运行时不支持任务栏：不传 --shell
        var noShell = SettingsChoice(current: current, shellSupported: false)
        noShell.shell = true
        check(noShell.envSetArgs(current: current), [], "不支持任务栏的运行时")

        // 旧版 Keainie 的 env list 没有这些键：按默认值（xinput、off）比
        let bare: [String: Any] = ["retina": true, "dpi": 192, "graphics": "auto"]
        let fromBare = SettingsChoice(current: bare, shellSupported: false)
        check(fromBare.envSetArgs(current: bare), [], "缺键时按默认值")
        print("启动设置的参数样本通过")
    }
}
