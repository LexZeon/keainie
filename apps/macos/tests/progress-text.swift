// swiftc apps/macos/{ProgressText,tests/progress-text}.swift -o "$TMPDIR/progress-text"
import Foundation

@main
enum ProgressTextTests {
    static func check(_ actual: String, _ expected: String) {
        if actual != expected {
            FileHandle.standardError.write(Data("显示缓冲应为 \(expected.debugDescription)，得到 \(actual.debugDescription)\n".utf8))
            exit(1)
        }
    }

    static func main() {
        let storage = NSMutableAttributedString(string: "")
        let style = NSAttributedString.Key("testStyle")
        func add(_ s: String, _ limit: Int, style value: String = "new") {
            ProgressText.append(s, to: storage, attributes: [style: value], limit: limit)
        }

        add("old\n", 8, style: "old")
        add("new\n", 8, style: "middle")
        check(storage.string, "old\nnew\n")
        add("end", 8)
        check(storage.string, "new\nend")
        check(storage.attribute(style, at: 0, effectiveRange: nil) as? String ?? "", "middle")
        check(storage.attribute(style, at: 4, effectiveRange: nil) as? String ?? "", "new")

        // 添加很长的单块；截点落在 emoji、组合音标、代理对、CRLF 与组合字符里。
        for cluster in ["🧑🏽‍🔧", "e\u{301}", "🔧", "\r\n", "🇨🇳"] {
            storage.setAttributedString(NSAttributedString(string: "old"))
            add("abc" + cluster + "新", 2)
            check(storage.string, "新")
        }
        storage.setAttributedString(NSAttributedString(string: "Ae"))
        add("\u{301}界", 2)
        check(storage.string, "界") // 上次追加的 e 和这次的组合音标是一个字符。
        add("", 2)
        check(storage.string, "界")
        add("🧑🏽‍🔧", 2)
        check(storage.string, "")
        add("完成", 2)
        check(storage.string, "完成")
        print("进度文本边界、属性和 Unicode 样本通过")
    }
}
