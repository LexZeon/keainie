# 界面文字（语言文件）

Keainie 给用户看的字放在这里，每种语言一个文件夹，代码里只写键（ADR 0213）。

- `zh-Hans.lproj/Localizable.strings`：简体中文，原文，也是别的语言缺了哪句时的退路。
- `en.lproj/Localizable.strings`：英文。

App 和命令行 `keainie` 用的是同一份（`cli.*`、`disc.*` 这些键是命令行的）。命令行编译时把这两份放进程序，挑语言跟着 App：
系统设置里给 Keainie 单独选的语言、系统的首选语言；临时换用 `KEAINIE_LANGUAGE=en keainie …`。

格式是苹果的 `.strings`：`"键" = "这句话";`。占位符只有 `%@` 和带编号的 `%1$@`、`%2$@`（译文可以换顺序），`%%` 是一个百分号。
改完用 `plutil -lint <文件>` 查格式，`sh scripts/test-swift.sh` 查键和占位符是不是和中文一样。

## App 和命令行的部分译文

按 ADR 0213 和 0374，`env stop` 的帮助、六句反馈，以及等待同一份下载时的提示和进度有 30 种语言。中英文随上面的全本，其余 28 份在 [cli](cli/) 下，编进命令行。
用户文件仍可以按键覆盖。[ADR 0395](../docs/adr/0395-appux.md) 的 27 个 `recovery.*` 键由 App 和命令行共用。
App 打包时把补译单独放在 `Contents/Resources/cli`，只取这组键，不把部分译文当成系统可选的全本。
语言选择仍以原来的全本和用户文件为准，补译按首选地区单独取。例子见 `apps/macos/tests/language-files.swift`。

## 不改 App 就换字、加语言

把 `<语言>.strings`（比如 `ja.strings`、`en.strings`）放进 `~/.keainie/languages/`，重新打开 Keainie 就生效：
同一个键的那句盖过 App 里的，新的语言会按系统的首选语言被挑中。占位符和中文原文不一样的那句会被忽略。

想换 Keainie 的语言：系统设置 → 通用 → 语言与地区 → 应用程序，给 Keainie 单独选。
临时试一下：在终端里运行 `KEAINIE_LANGUAGE=en /Applications/Keainie.app/Contents/MacOS/Keainie`。

## Interface text (language files)

User-facing text lives here, one folder per language; the code only uses keys (ADR 0213).
Simplified Chinese is the original and the fallback. To change wording or add a language without rebuilding,
put `<language>.strings` into `~/.keainie/languages/`. Placeholders: `%@`, `%1$@` (reorderable), `%%`.

## 底座和程序坞里的壳

按 ADR 0119，底座有自己的 30 份全本，含阿拉伯语和希伯来语（[ADR 0374](../docs/adr/0374-lang.md)），见 [底座语言文件](../base/crates/host/locales/)。
用户只要一份 `<语言>.strings`，放进 `KEAINIE_HOME`（默认 `~/.keainie`）下的 `languages`。
把 App、命令行和底座的键都放在里面，各自只取认识的键。比如给 `fr.strings` 加两行：

```text
"common.cancel" = "Annuler";
"base.paste" = "Coller";
```

重新启动，用 `KEAINIE_LANGUAGE=fr` 试。地区文件缺的句子先从同语言取，最后按 ADR 0213 回到中文。底座自己的文字和 Windows 程序的语言分开。
文件名、数字都用字符串占位符，译文可以按编号换顺序。需要不同复数形式时可以把计数写成「项目数」后面跟数字。
