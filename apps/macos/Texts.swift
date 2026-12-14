// 给用户看的字从语言文件里取，不写死在代码里（ADR 0213）。MIT。
//
// - 格式：苹果公开的 .strings（`"键" = "这句话";`，可以有注释），纯文本，不用重新编译就能改。
// - 包里的：`Keainie.app/Contents/Resources/<语言>.lproj/Localizable.strings`，仓库里放在 `locales/`（以后 CLI 也用这一份）。
//   设了 `KEAINIE_LOCALES` 就从那个文件夹读（同样的排法），测试和改翻译时用。
// - 用户自己的：`~/.keainie/languages/<语言>.strings`，盖过包里的同一句，也能新加一种语言。App 包签了名，不能改包里的东西。
// - 中文（zh-Hans）是原文，也是找不到时的退路；只认中文原文里有的键。译文的占位符和原文对不上的那句不用（坏文件不会弄崩界面）。
// - 占位符只有 `%@` 和带编号的 `%1$@`（译文可以换顺序），`%%` 是一个百分号；参数都是字。
import Foundation

struct Texts {
    static let source = "zh-Hans"

    /// 每种语言一张表：键 → 这句话（已经去掉了不能用的译文）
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

    // MARK: - 读文件

    /// 解析 .strings（苹果的属性列表格式里的一种）。坏了返回 nil，整个文件不要
    static func parse(_ data: Data) -> [String: String]? {
        guard let object = try? PropertyListSerialization.propertyList(from: data, format: nil) else { return nil }
        return object as? [String: String]
    }

    /// 包里的（或者 `KEAINIE_LOCALES`）：`<文件夹>/<语言>.lproj/Localizable.strings`
    static func readBundled(_ folder: URL) -> [String: [String: String]] {
        var tables: [String: [String: String]] = [:]
        for name in (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? [] where name.hasSuffix(".lproj") {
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
        for name in (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? [] where name.hasSuffix(".strings") {
            if let data = try? Data(contentsOf: folder.appendingPathComponent(name)), let table = parse(data) {
                tables[String(name.dropLast(".strings".count))] = table
            }
        }
        return tables
    }

    // MARK: - 合起来

    /// 用户的盖过包里的；只留中文原文里有、占位符和原文一样的句子
    static func make(bundled: [String: [String: String]], user: [String: [String: String]], preferences: [String]) -> Texts {
        let original = bundled[source] ?? [:]
        var tables: [String: [String: String]] = [:]
        for (language, table) in bundled {
            tables[language] = language == source ? table : usable(table, against: original)
        }
        for (language, table) in user {
            tables[language, default: [:]].merge(usable(table, against: original)) { _, mine in mine }
        }
        let chosen = choose(available: Array(tables.keys), preferences: preferences)
        return Texts(tables: tables, chain: chosen == source ? [source] : [chosen, source])
    }

    static func usable(_ table: [String: String], against original: [String: String]) -> [String: String] {
        table.filter { key, text in
            guard let source = original[key] else { return false }
            return slots(text) != nil && slots(text) == slots(source)
        }
    }

    /// 挑语言：照首选语言的先后，去掉地区、文字再找（`en-GB` → `en`）；中文的都退到简体（繁体还没有，简体比英文好读）。
    /// 一个都对不上时用英文，没有英文才用中文
    static func choose(available: [String], preferences: [String]) -> String {
        let have = Dictionary(available.map { ($0.lowercased(), $0) }, uniquingKeysWith: { first, _ in first })
        for preference in preferences {
            var tag = preference.replacingOccurrences(of: "_", with: "-").lowercased()
            while true {
                if let found = have[tag] {
                    return found
                }
                guard let dash = tag.lastIndex(of: "-") else { break }
                tag = String(tag[..<dash])
            }
            if tag == "zh", let simplified = have[source.lowercased()] {
                return simplified
            }
        }
        return have["en"] ?? source
    }

    // MARK: - 占位符

    /// 用到的参数编号（从 1 起，去重排好）；有 `%@`、`%1$@`、`%%` 以外的 `%` 就是 nil
    static func slots(_ template: String) -> [Int]? {
        var used = Set<Int>()
        var next = 1
        var ok = true
        walk(template) { token in
            switch token {
            case .literal: break
            case .argument(let index):
                if let index {
                    used.insert(index)
                } else {
                    used.insert(next)
                    next += 1
                }
            case .bad: ok = false
            }
        }
        return ok ? used.sorted() : nil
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
                out += args.indices.contains(at) ? args[at] : ""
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
            } else if let dollar = after.firstIndex(of: "$"), let index = Int(after[..<dollar]), index > 0,
                after[after.index(after: dollar)...].hasPrefix("@")
            {
                each(.argument(index))
                rest = after[after.index(after: dollar)...].dropFirst()
            } else {
                each(.bad("%"))
                rest = after
            }
        }
        each(.literal(String(rest)))
    }

    // MARK: - App 里用的那一份

    /// `KEAINIE_LOCALES`：只读这个文件夹（不读用户的），测试和改翻译时用；`KEAINIE_LANGUAGE`：不看系统，就用这种语言
    static let shared: Texts = {
        let environment = ProcessInfo.processInfo.environment
        let preferences = environment["KEAINIE_LANGUAGE"].map { [$0] } ?? Locale.preferredLanguages
        if let folder = environment["KEAINIE_LOCALES"] {
            return make(bundled: readBundled(URL(fileURLWithPath: folder)), user: [:], preferences: preferences)
        }
        let user = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".keainie/languages")
        return make(
            bundled: Bundle.main.resourceURL.map(readBundled) ?? [:], user: readUser(user), preferences: preferences)
    }()
}

/// 取一句给用户看的话（键在 `locales/zh-Hans.lproj/Localizable.strings`）
func tr(_ key: String, _ args: String...) -> String {
    Texts.shared.text(key, args)
}
