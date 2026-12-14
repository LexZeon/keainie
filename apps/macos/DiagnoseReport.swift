// Keainie.app 里「生成诊断报告」用：读 `keainie diagnose --json` 的结果（B63，ADR 0102）。MIT。
import Foundation

struct DiagnoseReport {
    /// 开 issue 的地址（用户自己点按钮才打开）
    static let issueURL = URL(string: "https://github.com/LexZeon/keainie/issues/new")!

    let file: URL
    let logCount: Int

    /// `{"path": 绝对路径, "logs": [...]}`；不是这个样子就不当成功
    init?(json: String) {
        guard let obj = try? JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any],
            let path = obj["path"] as? String, path.hasPrefix("/")
        else { return nil }
        file = URL(fileURLWithPath: path)
        logCount = (obj["logs"] as? [Any])?.count ?? 0
    }

    /// 写好以后给用户看的说明（访达里已经选中了这个文件）
    var advice: String {
        tr("diagnose.advice", file.lastPathComponent, String(logCount))
    }
}
