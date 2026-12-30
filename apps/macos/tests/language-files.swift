// Texts.swift 的测试：语言文件怎么读、挑哪种语言、找不到怎么退（ADR 0213）。MIT。
// 设了 KEAINIE_REPO 时还查仓库里的语言文件：英文和中文的键一样、占位符一样，代码里用到的键都有，搬过的文件里没有写死的中文，设置窗口的选项放得下。
import AppKit

@main
enum LanguageFilesTests {
    static var failures = 0

    static func check(_ ok: Bool, _ what: String) {
        if !ok {
            FileHandle.standardError.write(Data("没过：\(what)\n".utf8))
            failures += 1
        }
    }

    static func table(_ text: String) -> [String: String] {
        Texts.parse(Data(text.utf8)) ?? [:]
    }

    static func main() {
        // 格式就是苹果的 .strings：注释、转义都认；坏了整个文件不要
        let parsed = Texts.parse(Data("/* 注释 */\n\"a\" = \"x\\\"y\\nz\"; // 行尾注释\n\"b\"=\"%1$@ 和 %2$@\";\n".utf8))
        check(parsed == ["a": "x\"y\nz", "b": "%1$@ 和 %2$@"], "解析：\(String(describing: parsed))")
        check(Texts.parse(Data("\"a\" = \"没有结尾".utf8)) == nil, "坏的文件不要")

        // 挑语言：照系统的首选语言，去掉地区再找；中文的都退到简体；都没有用英文
        let both = ["zh-Hans", "en"]
        for (preferences, want) in [
            (["zh-Hans-CN"], "zh-Hans"), (["en-GB"], "en"), (["fr-FR", "zh-Hans-CN"], "zh-Hans"), (["fr-FR"], "en"),
            (["zh-CN"], "zh-Hans"), (["zh-Hant-TW"], "zh-Hans"), (["zh_TW"], "zh-Hans"), ([], "en"),
            (["ja-JP", "en-US"], "en"),
        ] {
            let got = Texts.choose(available: both, preferences: preferences)
            check(got == want, "\(preferences) 应该挑 \(want)，挑了 \(got)")
        }
        check(Texts.choose(available: both + ["ja"], preferences: ["ja-JP"]) == "ja", "用户加的日文")

        let zh = table("\"hi\" = \"你好\";\n\"both\" = \"%1$@ 在 %2$@\";\n\"only.zh\" = \"只有中文\";\n\"pct\" = \"100%% 和 %@\";")
        let en = table("\"hi\" = \"Hello\";\n\"both\" = \"%2$@ has %1$@\";\n\"pct\" = \"100%% and %@\";")
        let texts = Texts.make(bundled: ["zh-Hans": zh, "en": en], user: [:], preferences: ["en-US"])
        check(texts.text("hi", []) == "Hello", "英文")
        check(texts.text("only.zh", []) == "只有中文", "英文没有的退回中文")
        check(texts.text("nowhere", []) == "nowhere", "哪里都没有给键")
        check(texts.text("both", ["a", "b"]) == "b has a", "按编号换：\(texts.text("both", ["a", "b"]))")
        check(texts.text("pct", ["x"]) == "100% and x", "%% 和按顺序的 %@：\(texts.text("pct", ["x"]))")
        check(texts.text("hi", ["多余"]) == "Hello", "多给的参数不管")
        check(texts.text("both", ["a"]) == " has a", "少给的参数当空")

        // 命令行报错的开头（ADR 0213 第十三轮）：哪种语言的都去掉，App 和命令行说的不一样时也去得掉
        let errors = Texts.make(
            bundled: ["zh-Hans": table("\"cli.cmd.error\" = \"错误：%@\";"), "en": table("\"cli.cmd.error\" = \"Error: %@\";")],
            user: [:], preferences: ["en-US"])
        for (raw, want) in [
            ("错误：没有环境 a\n", "没有环境 a"), ("Error: no env a", "no env a"), ("  没有开头 ", "没有开头"), ("Error:x", "Error:x"),
        ] {
            check(errors.withoutErrorPrefix(raw) == want, "去掉报错开头：\(raw) 成了 \(errors.withoutErrorPrefix(raw))")
        }

        // 用户的语言文件：盖过包里的；占位符和中文原文对不上的那句不用；只认中文原文里有的键
        let user = [
            "en": table("\"hi\" = \"Hi there\";\n\"both\" = \"%1$@ %2$@ %3$@\";\n\"extra\" = \"x\";"),
            "ja": table("\"hi\" = \"こんにちは\";\n\"pct\" = \"%d\";"),
        ]
        let mixed = Texts.make(bundled: ["zh-Hans": zh, "en": en], user: user, preferences: ["en"])
        check(mixed.text("hi", []) == "Hi there", "用户的盖过包里的")
        check(mixed.text("both", ["a", "b"]) == "b has a", "占位符不对的不用，退回包里的英文")
        check(mixed.text("extra", []) == "extra", "中文原文里没有的键不认")
        let japanese = Texts.make(bundled: ["zh-Hans": zh, "en": en], user: user, preferences: ["ja-JP"])
        check(japanese.text("hi", []) == "こんにちは", "用户新加的语言")
        check(japanese.text("pct", ["x"]) == "100% 和 x", "%d 这种不认，退回中文")

        // Codex T-235 审出来的 7 处（C-036 定了怎么办）
        // 1 同一个编号多用一次：原文 1、2 各一次，译文 2、1、1 不用；换顺序照样可以
        check(Texts.slots("%2$@ %1$@ %1$@") != Texts.slots("%1$@ 和 %2$@"), "多用一次 1 号参数要看得出来")
        check(Texts.slots("%2$@ %1$@") == Texts.slots("%@ 和 %@"), "换顺序、按顺序的 %@ 和带编号的一样")
        let repeated = Texts.make(
            bundled: ["zh-Hans": zh, "en": en], user: ["en": table("\"both\" = \"%2$@ %1$@ %1$@\";")], preferences: ["en"])
        check(repeated.text("both", ["a", "b"]) == "b has a", "多用一次参数的译文不用：\(repeated.text("both", ["a", "b"]))")
        // 2 编号只认十进制数字：正号、空格不认
        check(Texts.slots("%+1$@") == nil, "%+1$@ 不认")
        check(Texts.slots("% 1$@") == nil, "% 1$@ 不认")
        check(Texts.slots("%0$@") == nil, "%0$@ 不认")
        check(Texts.slots("%99999999999999999999$@") == nil, "放不下的编号不认")
        // 3 整张都不能用的地区表不参加挑语言：用户的 en-GB 只有一句坏的，还是用包里的英文
        let badBritish = Texts.make(
            bundled: ["zh-Hans": zh, "en": en], user: ["en-GB": table("\"hi\" = \"%d\";")], preferences: ["en-GB"])
        check(badBritish.text("hi", []) == "Hello", "整张坏的 en-GB 不挡英文：\(badBritish.text("hi", []))")
        check(badBritish.text("pct", ["x"]) == "100% and x", "别的键也还是英文")
        // 4 只有中文原文里没有的键的表也不参加：日文只有陌生的键，首选 ja、en 时用英文
        let strangeJapanese = Texts.make(
            bundled: ["zh-Hans": zh, "en": en], user: ["ja": table("\"nothing\" = \"なし\";")], preferences: ["ja", "en"])
        check(strangeJapanese.text("hi", []) == "Hello", "没有能用的句子的日文不挡第二首选")
        // 5 文件名用下划线（en_GB.strings）、首选是 en-GB，也对得上
        let underscore = Texts.make(
            bundled: ["zh-Hans": zh, "en": en], user: ["en_GB": table("\"hi\" = \"Hiya\";")], preferences: ["en-GB"])
        check(underscore.text("hi", []) == "Hiya", "en_GB 对上 en-GB：\(underscore.text("hi", []))")
        // 6 大小写不同的是同一种语言：用户的 EN 只盖一句，别的还是包里的英文
        let upper = Texts.make(
            bundled: ["zh-Hans": zh, "en": en], user: ["EN": table("\"hi\" = \"Yo\";")], preferences: ["en-US"])
        check(upper.text("hi", []) == "Yo", "用户的 EN 盖过包里的 en：\(upper.text("hi", []))")
        check(upper.text("pct", ["x"]) == "100% and x", "EN 没盖的句子还是包里的英文：\(upper.text("pct", ["x"]))")
        // 7 全是空白的译文不用，退回包里的
        let blank = Texts.make(
            bundled: ["zh-Hans": zh, "en": en], user: ["en": table("\"hi\" = \"  \\n \";")], preferences: ["en"])
        check(blank.text("hi", []) == "Hello", "全是空白的译文不用：\(blank.text("hi", []).debugDescription)")

        // 用户的文件夹：只认 <语言>.strings，坏的跳过
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("keainie-languages-\(getpid())")
        try! FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try! Data("\"hi\" = \"こんにちは\";".utf8).write(to: folder.appendingPathComponent("ja.strings"))
        try! Data("\"hi\" = ".utf8).write(to: folder.appendingPathComponent("ko.strings"))
        try! Data("\"hi\" = \"x\";".utf8).write(to: folder.appendingPathComponent("notes.txt"))
        // 文件名去掉后缀是空的不算一种语言（Codex T-245 的 empty-tag；CLI 也是）
        try! Data("\"hi\" = \"x\";".utf8).write(to: folder.appendingPathComponent(".strings"))
        let read = Texts.readUser(folder)
        check(read == ["ja": ["hi": "こんにちは"]], "读用户的文件夹：\(read)")
        try! FileManager.default.createDirectory(
            at: folder.appendingPathComponent(".lproj"), withIntermediateDirectories: true)
        try! Data("\"hi\" = \"x\";".utf8).write(to: folder.appendingPathComponent(".lproj/Localizable.strings"))
        check(Texts.readBundled(folder).isEmpty, "没有语言名的 .lproj 不读：\(Texts.readBundled(folder))")
        try! FileManager.default.removeItem(at: folder)

        // 读哪些文件夹、先找哪种语言：和 CLI（crates/keainie/src/texts.rs）一样的规矩（Codex T-245）
        let home = URL(fileURLWithPath: "/Users/someone")
        let system = ["ja-JP"]
        var got = Texts.sources(environment: [:], home: home, systemPreferred: system)
        check(got.locales == nil && got.user.path == "/Users/someone/.keainie/languages" && got.preferences == system, "什么都没设：\(got)")
        got = Texts.sources(environment: ["KEAINIE_LOCALES": ""], home: home, systemPreferred: system)
        check(got.locales == nil, "KEAINIE_LOCALES 是空串当没设（以前读了当前文件夹）：\(got)")
        got = Texts.sources(environment: ["KEAINIE_LOCALES": "/tmp/x y"], home: home, systemPreferred: system)
        check(got.locales?.path == "/tmp/x y", "非空的照原样，不修剪：\(got)")
        for blank in ["", "  "] {
            got = Texts.sources(environment: ["KEAINIE_LANGUAGE": blank], home: home, systemPreferred: system)
            check(got.preferences == system, "KEAINIE_LANGUAGE「\(blank)」当没设：\(got)")
        }
        got = Texts.sources(environment: ["KEAINIE_LANGUAGE": "fr"], home: home, systemPreferred: system)
        check(got.preferences == ["fr"], "说了语言就只用它：\(got)")
        got = Texts.sources(environment: ["KEAINIE_HOME": "/Volumes/k"], home: home, systemPreferred: system)
        check(got.user.path == "/Volumes/k/languages", "用户的语言文件跟着 KEAINIE_HOME 走：\(got)")
        got = Texts.sources(environment: ["KEAINIE_HOME": "relative"], home: home, systemPreferred: system)
        check(got.user.path == "/Users/someone/.keainie/languages", "KEAINIE_HOME 不是绝对路径不用（和 OpenWith 一样）：\(got)")

        if let repo = ProcessInfo.processInfo.environment["KEAINIE_REPO"] {
            checkRepository(URL(fileURLWithPath: repo))
        }
        if failures > 0 {
            exit(1)
        }
    }

    /// 访达里文件类型的名字（ADR 0213「后来」第四轮）：Info.plist 里的 CFBundleTypeName 是英文，同时当键；
    /// 每种语言都有一份 InfoPlist.strings，键正好是这些名字，不多不少；Info.plist 里除了注释不再有中文。
    static func checkInfoPlist(_ repo: URL, locales: [String]) {
        let plist = repo.appendingPathComponent("apps/macos/Info.plist")
        guard let data = try? Data(contentsOf: plist),
              let info = try? PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any],
              let types = info["CFBundleDocumentTypes"] as? [[String: Any]]
        else {
            check(false, "读不了 \(plist.path) 的 CFBundleDocumentTypes")
            return
        }
        let names = Set(types.compactMap { $0["CFBundleTypeName"] as? String })
        check(names.count == types.count, "每个文件类型都要有不一样的 CFBundleTypeName")
        let source = String(decoding: data, as: UTF8.self)
        let comments = try! NSRegularExpression(pattern: "<!--.*?-->", options: [.dotMatchesLineSeparators])
        let bare = comments.stringByReplacingMatches(in: source, range: NSRange(source.startIndex..., in: source), withTemplate: "")
        check(bare.range(of: "[\\x{4e00}-\\x{9fff}]", options: .regularExpression) == nil, "Info.plist 里除了注释还有中文")
        for language in locales {
            let file = repo.appendingPathComponent("locales/\(language).lproj/InfoPlist.strings")
            guard let table = (try? Data(contentsOf: file)).flatMap(Texts.parse) else {
                check(false, "\(language).lproj 里要有能读的 InfoPlist.strings")
                continue
            }
            check(Set(table.keys) == names, "\(language) 的 InfoPlist.strings 和 Info.plist 的类型名对不上：\(Set(table.keys).symmetricDifference(names).sorted())")
            check(!table.values.contains { $0.trimmingCharacters(in: .whitespaces).isEmpty }, "\(language) 的 InfoPlist.strings 有空的译文")
        }
    }

    /// 已经搬到语言文件的源文件：里面不能再有写死的中文字串（ADR 0213 第 5 条）
    static let buildTool = "icon.swift"

    static func checkRepository(_ repo: URL) {
        let locales = repo.appendingPathComponent("locales")
        let bundled = Texts.readBundled(locales)
        guard let zh = bundled["zh-Hans"], let en = bundled["en"] else {
            check(false, "\(locales.path) 里要有 zh-Hans.lproj 和 en.lproj 的 Localizable.strings")
            return
        }
        check(Set(zh.keys) == Set(en.keys), "英文和中文的键不一样：\(Set(zh.keys).symmetricDifference(en.keys).sorted())")
        for (key, source) in zh {
            check(Texts.slots(source) != nil, "中文「\(key)」的占位符只能是 %@、%1$@ 这种")
            if let english = en[key] {
                check(Texts.slots(english) == Texts.slots(source), "「\(key)」英文的占位符和中文不一样")
            }
        }
        checkInfoPlist(repo, locales: Array(bundled.keys))
        // ADR 0395：补译可按地区命中，不能让原先有的其他语言变成中文。
        let partial = Texts.readUser(locales.appendingPathComponent("cli"))
        let keys = Set(zh.keys.filter { $0.hasPrefix("recovery.") })
        check(partial.count == 28 && keys.count == 27, "补译数目")
        for (lang, words) in partial {
            let prefs = [lang + "_XX", "en"]
            let base = Texts.make(bundled: bundled, user: [:], preferences: prefs)
            let shown = base.withRecovery(locales, preferences: prefs)
            check(shown.text("welcome.runtime", []) == base.text("welcome.runtime", []), "其他键不变")
            for key in keys {
                check(words[key] == shown.text(key, []), "\(lang) 缺 \(key)")
            }
        }
        let taiwan = ["zh_TW"]
        let tw = Texts.make(bundled: bundled, user: [:], preferences: taiwan).withRecovery(locales, preferences: taiwan)
        check(tw.text("recovery.copy", []) == partial["zh-Hant"]?["recovery.copy"], "繁体补译")
        let prefs = ["fr-CA"]
        let custom = Texts.make(bundled: bundled, user: ["fr": ["recovery.exit": "x"], "fr-CA": ["recovery.copy": "y"]],
                                preferences: prefs).withRecovery(locales, preferences: prefs)
        check(custom.text("recovery.exit", []) == "x" && custom.text("recovery.copy", []) == "y", "自订优先")
        check(custom.text("recovery.retry", []) == partial["fr"]?["recovery.retry"], "地区缺字用补译")
        // 真正最长的一句，以及比它还长的从右往左的用户译文。文件名里的占位符、引号原样显示。
        for words in [zh, en] {
            guard let longest = words.values.max(by: { $0.utf16.count < $1.utf16.count }) else { continue }
            let title = String(repeating: "تشغيل ", count: longest.utf16.count)
            let file = #"100% "%1$@" \ 文档😀.exe"#
            let more = Texts.make(bundled: bundled, user: ["ar": ["run.title": title + "%@"]], preferences: ["ar-EG"])
            check(more.text("run.title", [file]) == title + "\u{2068}" + file + "\u{2069}", "长标题里的文件名和方向")
            let popup = NSPopUpButton()
            popup.appendChoice(title, value: 96)
            popup.appendChoice(title, value: 192)
            popup.selectItem(at: 1)
            check(popup.numberOfItems == 2 && popup.selectedItem?.representedObject as? Int == 192, "两句翻得一样也保留原值")
            let button = NSButton(title: title, target: nil, action: nil)
            button.frame.size.width = 100
            button.fitTranslation()
            check(button.frame.width == 100 && button.toolTip == title && button.cell?.lineBreakMode == .byTruncatingTail, "长按钮不挤到旁边")
            for n in ["0", "1", "2", String(UInt64.max)] {
                check(Texts.fill(words["scale.percent"] ?? "", [n]) == n + "%", "百分号只展开一次")
            }
        }
        // 启动设置里的弹出按钮给 420 宽（main.swift 的 row），名字长了会被截成省略号：每种语言都要放得下。
        // 按钮的边框每版 macOS 不一样（27 上 47，15 上 103），本机过了不算，要看 CI 那台
        for (language, words) in bundled {
            for (key, title) in words where key.hasPrefix("settings.graphics_") || key.hasPrefix("settings.gamepad_") || key.hasPrefix("settings.clarity_") {
                let button = NSPopUpButton()
                button.addItem(withTitle: title)
                button.sizeToFit()
                check(button.frame.width <= 420, "\(language) 的「\(key)」太长，设置窗口里放不下：要 \(Int(button.frame.width))，只有 420")
            }
        }
        let mac = repo.appendingPathComponent("apps/macos")
        let files = (try? FileManager.default.contentsOfDirectory(atPath: mac.path)) ?? []
        let used = try! NSRegularExpression(pattern: #"\btr\("([^"]+)""#)
        let chinese = try! NSRegularExpression(pattern: #""[^"\n]*[\x{4e00}-\x{9fff}][^"\n]*""#)
        for name in files where name.hasSuffix(".swift") {
            guard let source = try? String(contentsOf: mac.appendingPathComponent(name), encoding: .utf8) else { continue }
            let whole = NSRange(source.startIndex..., in: source)
            for match in used.matches(in: source, range: whole) {
                let key = String(source[Range(match.range(at: 1), in: source)!])
                check(zh[key] != nil, "\(name) 用的键「\(key)」中文语言文件里没有")
            }
            guard name != buildTool else { continue }
            for line in source.split(separator: "\n") {
                let code = String(line).trimmingCharacters(in: .whitespaces)
                // 用户看不到的（比如认 keainie 命令行报错开头的「错误：」）在行尾写明「// 不是界面文字」
                if code.hasPrefix("//") || code.contains("// 不是界面文字") { continue }
                let range = NSRange(code.startIndex..., in: code)
                check(chinese.firstMatch(in: code, range: range) == nil, "\(name) 里有写死的中文：\(code)")
            }
        }
    }
}
