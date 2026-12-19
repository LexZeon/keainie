# 0308 目标清单第二次量：SumatraPDF、Python

- 状态：已采纳
- 日期：2026-12-18
- 相关：[0304](0304-target-list-any-windows-software.md)（目标清单）、[0305](0305-first-target-measurements.md)（第一次量）、[0307](0307-use-default-and-appkit-frames.md)

## 做了什么

主线轮，接着量 `docs/research/targets.md` 上的软件，这一轮两个：

- **SumatraPDF 3.6.1**（64 位便携版 zip）：官网下载页给的地址，跳到 `files.sumatrapdfreader.org`。官网和 GitHub 发布页都没有公布摘要
  （GitHub 的 3.6.1rel 发布不带文件），只能凭官网的 HTTPS 下载；sha256 记在清单里，以后再下可以对。
- **Python 3.14.11**（官方 `python-3.14.11-amd64.exe`）：sha256 和官方发布页一起给的 sigstore 签名包里记的摘要一样（签名本身没验）。

各放各的文件夹，默认运行时每个建一个新环境，底座用同一份文件，测完环境 `keainie env delete` 再清出废纸篓，日志、下载的都删了。

## 结果

| 软件 | 默认运行时 | 底座 |
|---|---|---|
| SumatraPDF | **2 档**：解开就能开，打开一个带中文的 PDF（Mac 的 `cupsfilter` 从文本做的），标题栏的中文文件名、正文的中文都对；翻页、搜字要操作界面，没做 | **1 档**：解开了；一开就自己退出（退出码 5），没窗口。它自己的检查报菜单、快捷键表是空的：`NtUserCreateMenu`、`NtUserCreatePopupMenu`、`NtUserThunkedMenuItemInfo`、`NtUserSetMenu`、`NtUserCreateAcceleratorTable` 这些底座没做，`NtGdiCreateDIBSection` 的映射文件那种也没做 |
| Python | **3 档**：静默装好 11 秒；脚本（300 万次循环、20 万项 JSON、sha256、写读中文名的文件）跑完结果对，0.55、0.69 秒；空跑 0.2 秒 | **1 档**：用默认运行时装好的那份；一开就退：`Fatal Python error: _Py_HashRandomization_Init: failed to get random numbers` |

- Python 没到 4 档：往管道里打中文报 `UnicodeEncodeError`，因为环境里的代码页是 1252（Mac 第一语言是英文，`GetACP` 答 1252、
  `GetUserDefaultLCID` 答 0x409）。真 Windows 英文系统往管道里打也是这样，不算错；但中文用户的 Mac 第一语言是英文、第二语言是中文的不少，
  要不要让代码页跟着第二语言走，记进待办，不在这一轮定。控制台窗口里用输入法打中文没测。
- 够快没量：Python 的参照是同版本的 Mac 原生版，这台 Mac 上只有 3.9（同一个脚本 0.41、0.43 秒，只当参考）。到了 4 档再量。
- 底座上的 Python 卡在取随机数：`python314.dll` 用 `BCryptGenRandom`，Wine 的 `bcrypt.dll` 经 `advapi32.SystemFunction036` 转到
  `cryptbase.dll`，它引入的系统调用只有 `NtQuerySystemInformation`；底座的这个调用只答 4 类，别的都说「不认得这一类」。下一轮底座查是哪一类、
  照什么做。

## 分数

- 默认运行时：7 → 12 / 130，还剩 94.6% → **90.8%**。
- 底座：2 → 4 / 130，还剩 98.5% → **96.9%**。

## 下一步

下一组底座第一轮：Python 在底座上取随机数（最小，能让一个目标从 1 档到 3 档），再是 SumatraPDF、7zFM 都要的菜单和快捷键表。
