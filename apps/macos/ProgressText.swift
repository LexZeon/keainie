// NSTextStorage 和 NSRange 都按 UTF-16 计数。删旧内容时保留完整的用户可见字符。
import Foundation

enum ProgressText {
    static func append(_ text: String, to storage: NSMutableAttributedString,
                       attributes: [NSAttributedString.Key: Any], limit: Int = 64 * 1024) {
        let limit = max(0, limit)
        let incoming = text as NSString
        storage.beginEditing()
        defer { storage.endEditing() }

        if incoming.length > limit {
            // 这块文字本身已经超限；只给保留的后缀创建带属性文本。
            let tail = incoming.substring(from: suffixStart(incoming, limit: limit))
            storage.setAttributedString(NSAttributedString(string: tail, attributes: attributes))
            return
        }
        storage.append(NSAttributedString(string: text, attributes: attributes))
        if storage.length > limit {
            // 在拼好的文本里取边界：组合音标可能和上一次追加的字符属于同一组。
            let start = suffixStart(storage.mutableString, limit: limit)
            storage.deleteCharacters(in: NSRange(location: 0, length: start))
        }
    }

    // 截点落在旧行中间，优先从下一行显示；若最新的一行本身太长，保留能装下的字符。
    private static func suffixStart(_ text: NSString, limit: Int) -> Int {
        let cut = text.rangeOfComposedCharacterSequence(at: text.length - limit - 1)
        let start = NSMaxRange(cut)
        guard start < text.length, text.character(at: start - 1) != 10 else { return start }
        let rest = NSRange(location: start, length: text.length - start)
        let newline = text.range(of: "\n", options: [], range: rest)
        guard newline.location != NSNotFound, NSMaxRange(newline) < text.length else { return start }
        return NSMaxRange(newline)
    }
}
