# 拼写检查和虚拟桌面：问 Mac 自己的词典、照真机答（2027-01-02，v5-139）

**一句话**：Windows 8 起系统自带一套拼写检查（`ISpellCheckerFactory`），Chromium、Electron、Qt WebEngine、聊天和写东西的软件拿它画红线、给建议。
以前我们没有这个类，这些软件要么没有红线，要么退回自己带的小词典。现在照真 Windows 写了一套接口，**词典用 Mac 自己的**：成品不带一个词典文件。

## 怎么接的

```
程序 → MsSpellCheckingFacility.dll → 底座（NtPowerInformation 里自己的一个号）→ NSSpellChecker（公开接口）
```

- 分词、哪些不查、哪个算多写一遍，都在底座自己这层（[spelling.rs](../../base/crates/nt/src/spelling.rs)），只把该查的词交给 Mac。
- 有哪些语言照这台 Mac 真有的词典列。
- 程序教的新词、忽略的词、替换对写在 Windows 环境自己的 `%APPDATA%\Microsoft\Spelling\<语言>\default.{dic,exc,acl}` 里，和真机同一个位置、同一种格式，
  **绝不改 Mac 上「学过的词」**。要查的字只交给本机的系统拼写服务，不出这台 Mac。

## 对真 Windows（两种位数一样）

| 题 | 段 | 行 | 不同 |
|---|---|---|---|
| [spell.cpp](../../tools/nt-answers/twenty/spell.cpp) | 建议、自己的词、选项、变了叫一声 | 66 | 0 |
| 同上 | 有哪些语言 | 20 | 1：我们真有英式英语的词典，那台真机没装 |
| 同上 | 查一段字 | 77 | 4：`ComprehensiveCheck` 不给「自动改成」的词，见下 |
| [spellodd.cpp](../../tools/nt-answers/twenty/spellodd.cpp) | 网址、路径、数字、重复、标点夹在字里 | 155 | 14：全是两本词典认不认得某个词 |
| 同上 | 写出来的文件 | 14 | 2：新教的替换对我们立刻生效，真机过一会儿才生效 |
| [desktops.cpp](../../tools/nt-answers/twenty/desktops.cpp) | 虚拟桌面 | 32 | 0 |

问出来的几条：

| 问什么 | 真机 |
|---|---|
| 不查的 | 网址、信箱、带 `\` 的路径、`#` 和 `@` 开头、带数字、全大写、64 个字以上、常见后缀的文件名 |
| 同一个词连写两遍 | 答「删掉」，不分大小写，中间只能是空格；`had had` 不算 |
| 前一个已经写错了 | 后一个就不算多写，各按各的错 |
| 夹在字里的 `'` `’` `.` `,` `:` | 不断词 |
| 不认的语言 / 空指针 / 空串 | `80070057` / `800706f4` / `80070057` |

## 有意不照的

- 中文、日文、泰文不标红：Mac 没有这几门的拼写词典，真机会把它们当英文标。
- `ComprehensiveCheck` 和 `Check` 一样：Mac 的自动改正每个词要 5～30 毫秒，长文会卡。
- 自己教的词立刻生效。

## 虚拟桌面

`IVirtualDesktopManager`（Chromium、Office 类软件开窗口时问「这扇窗在不在当前桌面」）：只有一个桌面、号固定；窗口在不在、是不是自己的、能不能挪，答法照真机。

出处：Apple AppKit 的 `NSSpellChecker` 文档，Microsoft Learn 的 Spell Checking API 和 `IVirtualDesktopManager`。
