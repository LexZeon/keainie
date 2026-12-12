# 0102：Keainie.app 里能直接生成诊断报告，不用开终端（B63）

- 状态：已采纳（自主决定）
- 日期：2026-12-11
- 关联：BACKLOG B63（顾问 1）、ADR 0083（keainie diagnose）、ADR 0079（--events）

## 背景
报告问题要先在终端运行 `keainie diagnose`，再到 ~/.keainie/diagnose 这个隐藏文件夹里找文件。
大多数用户是双击 exe 用 Keainie 的，出了问题时最不方便的就是开终端。MCP 的 diagnose 工具已经有了（ADR 0083）。

## 决定
1. 三个地方加「生成诊断报告…」按钮：
   - 直接打开 Keainie.app 时的说明窗口（窗口加宽到 540 点放下第三个按钮）；
   - 「没法打开某某」的错误提示（第二个按钮）；
   - 程序没能正常结束时，输出窗口底部（只在失败后出现，正常时不占地方）。
2. 点了在后台跑 `keainie diagnose --json`，写好后在访达里选中报告文件，提示里写清楚里面有什么、抹掉了什么、
   发出去之前自己看一遍、怎么拖进 issue；「去开 issue」按钮由用户自己点才打开浏览器。生成期间不会因为没有窗口而退出，
   连点不会同时跑两份。
3. 读结果的部分放在 `apps/macos/DiagnoseReport.swift`：输出不是 `{"path": 绝对路径, "logs": [...]}` 的样子就当失败、显示错误，
   不在访达里乱选东西。

## 实测
- `apps/macos/tests/diagnose-report.swift`（10 项，样例取自本机 `keainie diagnose --json` 的真实输出格式）：
  对空的桩编译失败 18 处，实现后全过。
- 整个 App 编译通过、没有警告。按钮和提示的样子还没有人看过（电脑控制在远程控制下不能用），等用户下次打开 Keainie 时看。

## 顺带记一笔
- 写这条时我在本机跑 `keainie diagnose --json` 看输出格式，忘了指定测试用的目录，在 ~/.keainie/diagnose 里生成了一份报告，
  当场删掉了（只删那一个文件）。
