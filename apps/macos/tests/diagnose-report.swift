// swiftc apps/macos/{DiagnoseReport,tests/diagnose-report}.swift -o "$TMPDIR/diagnose-report"
import Foundation

@main
enum DiagnoseReportTests {
    static func check(_ ok: Bool, _ what: String) {
        if !ok {
            FileHandle.standardError.write(Data("失败：\(what)\n".utf8))
            exit(1)
        }
    }

    static func main() {
        // keainie diagnose --json 的样子
        let out = """
            {
              "logs": ["steam-1.log", "demo-2-3.log"],
              "path": "/Users/someone/.keainie/diagnose/keainie-diagnose-20261211-165726.txt"
            }
            """
        let r = DiagnoseReport(json: out)
        check(r?.file.path == "/Users/someone/.keainie/diagnose/keainie-diagnose-20261211-165726.txt", "读出报告文件的位置")
        check(r?.logCount == 2, "读出附上了几个日志")
        let advice = r?.advice ?? ""
        check(advice.contains("2 个日志"), "说明里写了附上几个日志：\(advice)")
        check(advice.contains("发出去之前"), "说明里提醒发之前自己看一遍：\(advice)")
        check(advice.contains("拖进"), "说明里告诉用户怎么附到 issue：\(advice)")

        // 没有日志也能用
        check(DiagnoseReport(json: #"{"logs": [], "path": "/tmp/x.txt"}"#)?.logCount == 0, "没有日志")
        // 不是预期的输出：不当成成功
        check(DiagnoseReport(json: "") == nil, "空输出")
        check(DiagnoseReport(json: "诊断报告写好了：/tmp/x.txt") == nil, "不是 JSON")
        check(DiagnoseReport(json: #"{"logs": []}"#) == nil, "没有 path")
        check(DiagnoseReport(json: #"{"logs": [], "path": "x.txt"}"#) == nil, "path 不是绝对路径")
        check(DiagnoseReport.issueURL.absoluteString == "https://github.com/LexZeon/keainie/issues/new", "开 issue 的地址")
        print("DiagnoseReport：全部通过")
    }
}
