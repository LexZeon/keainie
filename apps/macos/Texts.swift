// 给用户看的字从语言文件里取，不写死在代码里（ADR 0213）。MIT。
//
// - 格式：苹果公开的 .strings（`"键" = "这句话";`，可以有注释），纯文本，不用重新编译就能改。
// - 包里的：`Keainie.app/Contents/Resources/<语言>.lproj/Localizable.strings`，仓库里放在 `locales/`（以后 CLI 也用这一份）。
//   设了 `KEAINIE_LOCALES` 就从那个文件夹读（同样的排法），测试和改翻译时用。
// - 用户自己的：`~/.keainie/languages/<语言>.strings`，盖过包里的同一句，也能新加一种语言。App 包签了名，不能改包里的东西。
// - 中文（zh-Hans）是原文，也是找不到时的退路；只认中文原文里有的键。译文的占位符和原文对不上的那句不用（坏文件不会弄崩界面），
//   全是空白的那句也不用；一句能用的都没有的语言不算有（Codex T-235，C-036）。
// - 语言名不分大小写、`_` 和 `-` 一样（`EN`、`en_GB` 就是 `en`、`en-GB`），同一种语言的几张表合成一张，用户的盖过包里的。
// - 占位符只有 `%@` 和带编号的 `%1$@`（译文可以换顺序，编号只认十进制数字），`%%` 是一个百分号；参数都是字。
//   每个参数用几次要和原文一样（原文用一次的，译文不能用两次）。
import AppKit

struct Texts {
    static let source = "zh-Hans"

    /// 每种语言一张表（语言名是 [`tag`] 过的）：键 → 这句话（已经去掉了不能用的译文）
    let tables: [String: [String: String]]
    /// 先找哪种语言，再找哪种（最后总是中文）
    let chain: [String]

    /// 取一句话，把占位符换成参数。哪里都没有就给键本身，免得界面上一片空白
    func text(_ key: String, _ args: [String]) -> String {
        for language in chain {
            if let template = tables[language]?[key] {
                return Texts.fill(template, args)
            }
        }
        return key
    }

    /// 去掉 keainie 命令行报错的开头（`cli.cmd.error`，中文是「错误：」）。两边挑语言的法子一样，
    /// 还是哪种语言的开头都认：用户的语言文件夹、`KEAINIE_LANGUAGE` 让两边说的不一样时也去得掉（ADR 0213 第十三轮）
    func withoutErrorPrefix(_ s: String) -> String {
        let t = s.trimmingCharacters(in: .whitespacesAndNewlines)
        let prefixes = tables.values.compactMap { table -> String? in
            guard let template = table["cli.cmd.error"], template.hasSuffix("%@") || template.hasSuffix("%1$@") else { return nil }
            let prefix = String(template.dropLast(template.hasSuffix("%1$@") ? 4 : 2))
            return prefix.isEmpty ? nil : prefix
        }
        for prefix in prefixes.sorted(by: { $0.count > $1.count }) where t.hasPrefix(prefix) {
            return String(t.dropFirst(prefix.count))
        }
        return t
    }

    // MARK: - 读文件

    /// 解析 .strings（苹果的属性列表格式里的一种）。坏了返回 nil，整个文件不要
    static func parse(_ data: Data) -> [String: String]? {
        guard let object = try? PropertyListSerialization.propertyList(from: data, format: nil) else { return nil }
        return object as? [String: String]
    }

    /// 包里的（或者 `KEAINIE_LOCALES`）：`<文件夹>/<语言>.lproj/Localizable.strings`
    static func readBundled(_ folder: URL) -> [String: [String: String]] {
        var tables: [String: [String: String]] = [:]
        for name in (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []
        where name.hasSuffix(".lproj") && name.count > ".lproj".count {
            let file = folder.appendingPathComponent(name).appendingPathComponent("Localizable.strings")
            if let data = try? Data(contentsOf: file), let table = parse(data) {
                tables[String(name.dropLast(".lproj".count))] = table
            }
        }
        return tables
    }

    /// 用户的：`<文件夹>/<语言>.strings`
    static func readUser(_ folder: URL) -> [String: [String: String]] {
        var tables: [String: [String: String]] = [:]
        // 文件名去掉后缀是空的（`.strings`）不算一种语言，CLI 也是
        for name in (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []
        where name.hasSuffix(".strings") && name.count > ".strings".count {
            if let data = try? Data(contentsOf: folder.appendingPathComponent(name)), let table = parse(data) {
                tables[String(name.dropLast(".strings".count))] = table
            }
        }
        return tables
    }

    // MARK: - 合起来

    /// 语言名的同一种写法：`_` 换成 `-`、都小写（`EN_gb` → `en-gb`）
    static func tag(_ language: String) -> String {
        language.replacingOccurrences(of: "_", with: "-").lowercased()
    }

    /// 包里的先、用户的后，后来的盖过先前的；同一边有几张是同一种语言（`en`、`EN`）时按原来的名字排好再合，结果每次一样。
    /// 只留中文原文里有、占位符和原文一样、不全是空白的句子；一句都不剩的语言不参加挑语言
    static func make(bundled: [String: [String: String]], user: [String: [String: String]], preferences: [String]) -> Texts {
        let sourceTag = tag(source)
        let original = bundled.filter { tag($0.key) == sourceTag }.sorted { $0.key < $1.key }
            .reduce(into: [String: String]()) { all, next in all.merge(next.value) { _, later in later } }
        var tables: [String: [String: String]] = [sourceTag: original]
        for (fromUser, side) in [(false, bundled), (true, user)] {
            for (language, table) in side.sorted(by: { $0.key < $1.key }) {
                // 包里的中文是原文，照原样；用户的中文也要过一遍（只能改字，不能改占位符）
                let isSource = tag(language) == sourceTag && !fromUser
                tables[tag(language), default: [:]].merge(isSource ? table : usable(table, against: original)) { _, later in
                    later
                }
            }
        }
        tables = tables.filter { $0.key == sourceTag || !$0.value.isEmpty }
        let chosen = choose(available: Array(tables.keys), preferences: preferences)
        return Texts(tables: tables, chain: chosen == sourceTag ? [sourceTag] : [chosen, sourceTag])
    }

    static func usable(_ table: [String: String], against original: [String: String]) -> [String: String] {
        table.filter { key, text in
            guard let source = original[key], !text.allSatisfy(\.isWhitespace) else { return false }
            return slots(text) != nil && slots(text) == slots(source)
        }
    }

    /// 挑语言：照首选语言的先后，去掉地区、文字再找（`en-GB` → `en`）；中文的都退到简体（繁体还没有，简体比英文好读）。
    /// 一个都对不上时用英文，没有英文才用中文
    static func choose(available: [String], preferences: [String]) -> String {
        let have = Dictionary(available.sorted().map { (tag($0), $0) }, uniquingKeysWith: { first, _ in first })
        for preference in preferences {
            var wanted = tag(preference)
            while true {
                if let found = have[wanted] {
                    return found
                }
                guard let dash = wanted.lastIndex(of: "-") else { break }
                wanted = String(wanted[..<dash])
            }
            if wanted == "zh", let simplified = have[tag(source)] {
                return simplified
            }
        }
        return have["en"] ?? have[tag(source)] ?? source
    }

    /// ADR 0374、0395：与 CLI 一样单独挑补译。只用恢复提示，不让部分翻译改变其他键的退路。
    func withRecovery(_ root: URL, preferences: [String]) -> Texts {
        let dir = root.appendingPathComponent("cli")
        let names = ((try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? [])
            .filter { $0.hasSuffix(".strings") }.map { String($0.dropLast(".strings".count)) }
        let wanted = preferences.map { language -> String in
            let parts = Self.tag(language).split(separator: "-")
            if parts.count > 1, parts[0] == "zh", ["tw", "hk", "mo"].contains(parts[1]) { return "zh-Hant" }
            return language
        }
        let language = Self.choose(available: names + [Self.source, "en"], preferences: wanted)
        let chosen = Self.tag(language)
        guard names.contains(language), let active = chain.first, let original = tables[Self.tag(Self.source)],
              let data = try? Data(contentsOf: dir.appendingPathComponent(language + ".strings")),
              let words = Self.parse(data) else { return self }
        var merged = tables
        for (key, value) in Self.usable(words, against: original) where key.hasPrefix("recovery.") {
            if active == "en" || active == Self.tag(Self.source) || tables[active]?[key] == nil {
                merged[active, default: [:]][key] = tables[chosen]?[key] ?? value
            }
        }
        return Texts(tables: merged, chain: chain)
    }

    // MARK: - 占位符

    /// 用到的参数编号（从 1 起，排好，用几次就有几个）；有 `%@`、`%1$@`、`%%` 以外的 `%` 就是 nil
    static func slots(_ template: String) -> [Int]? {
        var used: [Int] = []
        var next = 1
        var ok = true
        walk(template) { token in
            switch token {
            case .literal: break
            case .argument(let index):
                if let index {
                    used.append(index)
                } else {
                    used.append(next)
                    next += 1
                }
            case .bad: ok = false
            }
        }
        return ok ? used.sorted() : nil
    }

    // Unicode UAX #9 的 FSI / PDI。混排时让文件名、编号自己决定方向，标点不跟着跑。
    static func isolated(_ value: String, in template: String) -> String {
        let rtl = { (s: String) in s.unicodeScalars.contains { (0x0590...0x08FF).contains($0.value) || (0xFB1D...0xFEFC).contains($0.value) } }
        guard !value.isEmpty, rtl(template) || rtl(value) else { return value }
        return "\u{2068}" + value + "\u{2069}"
    }

    static func fill(_ template: String, _ args: [String]) -> String {
        var out = ""
        var next = 0
        walk(template) { token in
            switch token {
            case .literal(let text): out += text
            case .argument(let index):
                let at = index.map { $0 - 1 } ?? next
                if index == nil { next += 1 }
                if args.indices.contains(at) { out += isolated(args[at], in: template) }
            case .bad(let text): out += text
            }
        }
        return out
    }

    enum Token {
        case literal(String)
        /// nil：按顺序的 `%@`
        case argument(Int?)
        case bad(String)
    }

    static func walk(_ template: String, _ each: (Token) -> Void) {
        var rest = Substring(template)
        while let percent = rest.firstIndex(of: "%") {
            each(.literal(String(rest[..<percent])))
            let after = rest[rest.index(after: percent)...]
            if after.hasPrefix("%") {
                each(.literal("%"))
                rest = after.dropFirst()
            } else if after.hasPrefix("@") {
                each(.argument(nil))
                rest = after.dropFirst()
            } else if let (index, end) = numbered(after) {
                each(.argument(index))
                rest = after[end...]
            } else {
                each(.bad("%"))
                rest = after
            }
        }
        each(.literal(String(rest)))
    }

    /// `%` 后面紧跟的十进制数字、`$`、`@`：返回编号和 `@` 后面的位置。正号、空格、0、放不下的数都不算
    static func numbered(_ text: Substring) -> (Int, Substring.Index)? {
        let digits = text.prefix { $0.isASCII && $0.isNumber }
        guard !digits.isEmpty, let index = Int(digits), index > 0 else { return nil }
        let after = text[digits.endIndex...]
        guard after.hasPrefix("$@") else { return nil }
        return (index, after.index(after.startIndex, offsetBy: 2))
    }

    // MARK: - App 里用的那一份

    static let shared: Texts = {
        let chosen = sources(
            environment: ProcessInfo.processInfo.environment,
            home: FileManager.default.homeDirectoryForCurrentUser, systemPreferred: Locale.preferredLanguages)
        let root = chosen.locales ?? Bundle.main.resourceURL
        let texts = make(bundled: root.map(readBundled) ?? [:],
                         user: chosen.locales == nil ? readUser(chosen.user) : [:], preferences: chosen.preferences)
        return root.map { texts.withRecovery($0, preferences: chosen.preferences) } ?? texts
    }()

    /// 读哪些文件夹、先找哪种语言，和 CLI（`crates/keainie/src/texts.rs`）同一套规矩（Codex T-245）：
    /// - `KEAINIE_LOCALES`：只读这个文件夹（不读用户的），测试和改翻译时用；空串当没设（以前空串读了当前文件夹），非空的照原样不修剪
    /// - `KEAINIE_LANGUAGE`：不看系统，就用这种语言；全是空白当没设
    /// - 用户的：`<Keainie 的根目录>/languages`（`keainieHome(environment:home:)`）
    static func sources(environment: [String: String], home: URL, systemPreferred: [String]) -> (
        locales: URL?, user: URL, preferences: [String]
    ) {
        let language = environment["KEAINIE_LANGUAGE"].flatMap { $0.trimmingCharacters(in: .whitespaces).isEmpty ? nil : $0 }
        let locales = environment["KEAINIE_LOCALES"].flatMap { $0.isEmpty ? nil : URL(fileURLWithPath: $0) }
        return (
            locales, keainieHome(environment: environment, home: home).appendingPathComponent("languages"),
            language.map { [$0] } ?? systemPreferred
        )
    }

    /// Keainie 的根目录：`KEAINIE_HOME` 是绝对路径就是它，不然 `~/.keainie`（App 里都照这个，`OpenWith.envsFolder` 也是）。
    /// CLI 还认相对路径（从它启动时的文件夹算），App 没有像样的「当前文件夹」，不认
    static func keainieHome(environment: [String: String], home: URL) -> URL {
        if let h = environment["KEAINIE_HOME"], h.hasPrefix("/") {
            return URL(fileURLWithPath: h)
        }
        return home.appendingPathComponent(".keainie")
    }
}

/// 取一句给用户看的话（键在 `locales/zh-Hans.lproj/Localizable.strings`）
func tr(_ key: String, _ args: String...) -> String {
    Texts.shared.text(key, args)
}

/// AppKit 的 lineBreakMode、toolTip：定宽的控件不挤到旁边，悬停、辅助功能仍读得到全文。
extension NSControl {
    func fitTranslation() {
        if let popup = self as? NSPopUpButton {
            popup.cell?.lineBreakMode = .byTruncatingTail
            for item in popup.itemArray { item.toolTip = item.title }
        } else if let button = self as? NSButton {
            button.cell?.lineBreakMode = .byTruncatingTail
            button.toolTip = button.title
            button.setAccessibilityLabel(button.title)
        } else if let label = self as? NSTextField {
            if label.cell?.wraps == false { label.lineBreakMode = .byTruncatingTail }
            label.toolTip = label.stringValue
        }
    }
}

extension NSPopUpButton {
    /// AppKit 的 addItem(withTitle:) 会合并同名项。译文可能相同，用独立的 NSMenuItem 保留顺序和值。
    func appendChoice(_ title: String, value: Any? = nil) {
        let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
        item.representedObject = value
        item.toolTip = title
        menu?.addItem(item)
    }
}

extension NSAlert {
    /// 系统按最长的按钮排版。限制显示宽度，按完整字符截，保留完整的操作名。
    func translatedButton(_ title: String) {
        let font = NSFont.systemFont(ofSize: NSFont.systemFontSize)
        var shown = title
        if (title as NSString).size(withAttributes: [.font: font]).width > 240 {
            shown = String(title.prefix(32))
            while !shown.isEmpty && ((shown + "…") as NSString).size(withAttributes: [.font: font]).width > 240 {
                shown.removeLast()
            }
            shown += "…"
        }
        let button = addButton(withTitle: shown)
        button.toolTip = title
        button.setAccessibilityLabel(title)
    }
}
