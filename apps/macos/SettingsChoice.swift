// 启动设置窗口里选的值（B78、B86）。和环境现在的值比，只把改了的项交给 `keainie env set`。
// 不依赖界面，测试在 apps/macos/tests/settings-changes.swift。
struct SettingsChoice {
    var retina: Bool
    var dpi: Int
    var graphics: String
    /// 运行时不支持任务栏（k5 以前）时不传 --shell。
    var shell: Bool
    let shellSupported: Bool
    /// 手柄照原样交给游戏（--gamepad raw）；默认 xinput：PlayStation 手柄当 XInput 手柄。
    var gamepadRaw: Bool
    var optionAlt: Bool
    var commandCtrl: Bool

    /// 按环境现在的值初始化。旧版 Keainie 的 env list 缺的键按默认值。
    init(current: [String: Any], shellSupported: Bool) {
        retina = current["retina"] as? Bool ?? true
        dpi = current["dpi"] as? Int ?? 96
        graphics = current["graphics"] as? String ?? "auto"
        shell = current["shell"] as? Bool ?? false
        self.shellSupported = shellSupported
        gamepadRaw = current["gamepad_raw"] as? Bool ?? false
        optionAlt = current["option_alt"] as? Bool ?? false
        commandCtrl = current["command_ctrl"] as? Bool ?? false
    }

    func envSetArgs(current: [String: Any]) -> [String] {
        let was = SettingsChoice(current: current, shellSupported: shellSupported)
        let onOff = { (b: Bool) in b ? "on" : "off" }
        var args: [String] = []
        if retina != was.retina { args += ["--retina", onOff(retina)] }
        if dpi != was.dpi { args += ["--dpi", "\(dpi)"] }
        if graphics != was.graphics { args += ["--graphics", graphics] }
        if shellSupported && shell != was.shell { args += ["--shell", onOff(shell)] }
        if gamepadRaw != was.gamepadRaw { args += ["--gamepad", gamepadRaw ? "raw" : "xinput"] }
        if optionAlt != was.optionAlt { args += ["--option-alt", onOff(optionAlt)] }
        if commandCtrl != was.commandCtrl { args += ["--command-ctrl", onOff(commandCtrl)] }
        return args
    }
}
