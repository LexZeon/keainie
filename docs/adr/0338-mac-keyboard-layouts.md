# 0338　键位照扫描码，字符照 Mac 的键盘布局

2026-12-27，试做。接 [0293](0293-keyboard-layout-and-thread-alerts.md)、[0328](0328-resident.md) 和 [0330](0330-console-window.md)。[实测、对照题和待问项](../research/layouts.md)。

## 依据

微软《Keyboard Input Overview》《Virtual-Key Codes》把位置、虚拟键、字符分开。按德语键盘的 Z，要让按扫描码认位置的程序看到 15（十六进制），按字母登记快捷键的程序看到 VK_Z，收文字的程序看到 z。
微软《Keyboard Identifiers and Input Method Editors》列 KLID。《MapVirtualKeyExW》《ToUnicodeEx》《VkKeyScanExW》《GetKeyNameTextW》各问其中一段。
美式键的细节有真 Windows 的 [w_keyboard.h](../../tools/nt-answers/w_keyboard.h)、[q_kbdus.c](../../tools/nt-answers/q_kbdus.c)。
其他布局只凭号码不能重建键面。同一种语言在 Mac 上也有好几种排法。

苹果 Text Input Source Services 提供当前输入法底下的键盘布局和可枚举的输入源。Unicode Utilities 的 UCKeyTranslate 接受位置、修饰键、键盘种类、上一次的状态，交回 UTF-16 和新状态。即使已经出了字，新状态也可能非零。

## 决定

- 第一回建窗口或用到布局，才在 Mac 主线程上用 dlopen 装 Carbon。用 TISCopyCurrentKeyboardLayoutInputSource，缺 Unicode 数据再问可打 ASCII 的布局。用 TISCreateInputSourceList 只读地列启用的布局，按名字装时也能看未启用的。绝不选中、启用或停用输入源。
- 128 个位置里，打字的键预先翻 Shift、大写锁、Option 八档和能到达的死键后续，功能键和控制字符沿用 0293。表只留整数和字，不留系统对象。每张表至多 128 种状态，每次至多 255 格。按键时不调苹果的翻译函数。
- 位置沿用 0272。先排 OEM，再认无修饰和上档里实际出现的拉丁字母、数字，互换位置以保持正反查一致。右 Option 默认借左 Ctrl，再按右 Alt。微软《VkKeyScanExW》说明 AltGr 的换档值是 6，左 Option 留给菜单和 Alt 快捷键。两侧如何分是底座的选择。把环境里 `HKCU\Software\Wine\Mac Driver` 的字符串 `RightOptionIsAltGr` 设成 `n` 再开程序，两边就都是 Alt。真 Ctrl、Command 借的 Ctrl 和右 Option 共用按下状态。
- 微软《WM_INPUTLANGCHANGEREQUEST》《WM_INPUTLANGCHANGE》和真机 `Window/defproc_zero_0050` 决定通知次序。Mac 通知只交给输入线程。投请求给焦点，子窗口默认转父窗口，过程可以拒绝。接受时先换表、清旧重音、重登记热键，再通知顶层，默认过程传给子窗口。请求后紧跟的键等窗口线程下一次取消息再按结果解释。回调前放开布局、热键、队列的锁。
- 装过的表进程共用，选中的表和死键状态按线程放。补丁 [0350](../../base/wine-patches/0350-user32-load-layout.patch) 把八位标准 KLID 交给底座，用 NtUserActivateKeyboardLayout 标志最高位区分装入。没有 KLF_ACTIVATE 只装入。标志位是双方的内部约定。只支持列出的标准号，低高字用同一个语言号，没认出名字的当前布局借用 00000409，字符仍照原数据。
- 直接送 UTF-16 的 VK_PACKET 沿用真机 PK 题，不合成、不吃掉死键。控制台的普通布局保留按键路径，输入法交给原有的 NSTextInputContext。普通窗口的组字另做。

## 后果

程序能按位置玩，也能按字母登记热键。首用和换布局要翻表。两个源共用同一个 KLID 时不能用 HKL 同时区分它们。没有新造各国语言的键盘 DLL，不能拿美式 KbdLayerDescriptor 当成别国的表。非美式功能键本地名称、JIS 和 OEM 的逐格答案还要真机确认。

## 后来（2026-12-28，B185）

[六份真机答卷的复测](../research/keys.md)给出了当时的键面、修饰档和重音组合。装入标准号时，桌面仍先找 Mac 的键盘表，缺表才用这六份实测做后备。无头环境装入时反过来，已有的表仍复用。这样小题可以不问 Mac，别的布局也保留原有的只读查找。后备只提供键面与组合规则，功能键名、正反查、状态和消息仍走同一套。0411 仅覆盖那次测到的字母区。没有补造其他键盘 DLL，也没改变安装、激活或默认输入源。
