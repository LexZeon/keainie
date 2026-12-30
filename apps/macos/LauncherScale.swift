// 启动器设置窗口的 DPI 选项。环境可以用 96～480 之间的任意整数，打开设置要保留原值。
struct LauncherScale {
    private static let presets = [96, 120, 144, 168, 192, 240, 288]
    let dpis: [Int]
    let selected: Int

    init(currentDPI: Int) {
        if let index = Self.presets.firstIndex(of: currentDPI) {
            dpis = Self.presets
            selected = index
        } else {
            selected = Self.presets.count
            dpis = Self.presets + [currentDPI]
        }
    }

    func title(for dpi: Int) -> String {
        Self.presets.contains(dpi) ? tr("scale.percent", String(dpi * 100 / 96)) : tr("scale.current_dpi", String(dpi))
    }
}
