# 界面文字（语言文件）

Keainie 给用户看的字放在这里，每种语言一个文件夹，代码里只写键（ADR 0213）。

- `zh-Hans.lproj/Localizable.strings`：简体中文，原文，也是别的语言缺了哪句时的退路。
- `en.lproj/Localizable.strings`：英文。

App 和命令行 `keainie` 用的是同一份（`cli.*`、`disc.*` 这些键是命令行的）。命令行编译时把这两份放进程序，挑语言跟着 App：
系统设置里给 Keainie 单独选的语言、系统的首选语言；临时换用 `KEAINIE_LANGUAGE=en keainie …`。

格式是苹果的 `.strings`：`"键" = "这句话";`。占位符只有 `%@` 和带编号的 `%1$@`、`%2$@`（译文可以换顺序），`%%` 是一个百分号。
改完用 `plutil -lint <文件>` 查格式，`sh scripts/test-swift.sh` 查键和占位符是不是和中文一样。

## 不改 App 就换字、加语言

把 `<语言>.strings`（比如 `ja.strings`、`en.strings`）放进 `~/.keainie/languages/`，重新打开 Keainie 就生效：
同一个键的那句盖过 App 里的，新的语言会按系统的首选语言被挑中。占位符和中文原文不一样的那句会被忽略。

想换 Keainie 的语言：系统设置 → 通用 → 语言与地区 → 应用程序，给 Keainie 单独选。
临时试一下：在终端里运行 `KEAINIE_LANGUAGE=en /Applications/Keainie.app/Contents/MacOS/Keainie`。

## Interface text (language files)

User-facing text lives here, one folder per language; the code only uses keys (ADR 0213).
Simplified Chinese is the original and the fallback. To change wording or add a language without rebuilding,
put `<language>.strings` into `~/.keainie/languages/`. Placeholders: `%@`, `%1$@` (reorderable), `%%`.
