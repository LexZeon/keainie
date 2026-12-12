# 0123：没有公开文档的调用不算分；记分牌的门禁按题比

- 状态：已采用（2026-12-12，自主决定；顾问提的建议，核实后改了一处）

## 依据的事实
- 第 ① 关要写的 34 种系统调用里，还有 13 种没出题。在微软的文档网站上查：
  - 7 种有页面：NtQuerySection、NtOpenDirectoryObject、NtOpenSection、NtOpenKeyEx、NtQueryInformationThread、NtTerminateProcess、NtFsControlFile（有的用 Zw 开头的名字）。
  - 6 种查不到页面：NtGetNlsSectionPtr、NtInitializeNlsFiles、NtGetNextThread、NtContinue、NtQueryDefaultLocale、NtSetDefaultLocale。
- 按总分设门禁会惩罚出题：给全对的调用加一道难题，它就从 1 分变 0 分。这次加 exe 的题就新增了 3 道 k6 没对的。

## 推出的做法
1. 那 6 种归为「Wine 内部接口」：第 ① 关里只有借来的 Wine ntdll.dll 在调用，照它需要的约定写，单独列出，不算分。换掉 ntdll.dll 时再处理。
2. 它们在程序那边看得见的效果，用有文档的 Win32 函数出题，比如用 `GetUserDefaultLCID` 读地区。
3. 所以记分牌的满分最多是 28（34 减 6），现在有题的是 21 种。
4. 门禁用 `tools/nt-answers/answers.sh ratchet <新> <旧>`：以前对的题变错就失败；新题可以先错着，会列出来。被测的没跑完也失败。

## 什么数据出现就改主意
- 有程序直接调用那 6 种里的某一种：给它单独出题，答案只从真 Windows 来。
