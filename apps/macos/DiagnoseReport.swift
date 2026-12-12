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
        "访达里选中的就是它：\(file.lastPathComponent)。\n"
            + "里面有自检结果、运行时和环境的设置、最近 \(logCount) 个日志的最后几行；"
            + "用户名、电脑名、邮箱、Steam 账号和 IP 地址已经抹掉了，发出去之前请自己打开看一遍。\n"
            + "开 issue 时写清楚是哪个程序、做了什么，再把这个文件拖进输入框。"
    }
}
