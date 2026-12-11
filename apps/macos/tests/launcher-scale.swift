import Foundation

@main
enum LauncherScaleTests {
    static func main() {
        for dpi in 96...480 {
            let scale = LauncherScale(currentDPI: dpi)
            guard scale.dpis.indices.contains(scale.selected), scale.dpis[scale.selected] == dpi else {
                FileHandle.standardError.write(Data("原有 \(dpi) DPI 没有原样选中\n".utf8))
                exit(1)
            }
        }
    }
}
