# 中文输入：Mac 的输入法在 Windows 程序里（B95）

本机实测，2026-12-12。M2 Max，macOS 27.2.1，系统自带的简体拼音，k6 运行时，Retina 开、DPI 192。
探针是 [`tools/ime-probe`](../../tools/ime-probe/probe.c)：一个 Windows 程序按几种常见做法接输入法，
[`ime-keys.m`](../../tools/ime-probe/ime-keys.m) 只给这个程序发按键，再比较前后多出来的浮动窗口，读出候选窗口的位置（不截屏）。

## 结论
**能打中文，按键也不会漏给程序；毛病在候选窗口的位置**，很多程序的候选窗口会跑到屏幕左上角。

| 项目 | 结果 |
|---|---|
| 打「nihao」选字上屏 | 编辑框、自己画界面的程序、不处理输入法消息的老程序，都收到「你好」 |
| 拼音没选完时，字母有没有漏给程序 | 没有，程序看到的都是 `VK_PROCESSKEY`（表示被输入法吃掉了） |
| 程序关掉输入法（`ImmAssociateContext` 传 NULL，多数游戏不打字时这样做） | 字母原样给程序，中文输入法开着也不影响 |
| 退格删拼音、Esc 取消、回车上屏原字母 | 和 Mac 程序里一样 |

## 候选窗口的位置
光标的实际位置是 426～428,353～372（点）。

| 程序怎么告诉输入法光标在哪 | 候选窗口 |
|---|---|
| 标准编辑框（显示着的系统光标） | 409,385，在光标正下方，正确 |
| 得到焦点时就调 `ImmSetCompositionWindow` | 408,366，看着对，其实是下面第 1、5 条的误差凑巧抵消 |
| 组字开始时才调 `ImmSetCompositionWindow` | 5,329：横向在屏幕最左边 |
| 只调 `ImmSetCandidateWindow` | 5,30：屏幕左上角 |
| 系统光标移动过但没显示 | 5,30：屏幕左上角 |
| 什么都不说的老程序 | 5,30：屏幕左上角 |

读 Wine（CrossOver 26.3.0 的 LGPL 源码）找到的原因：
1. **窗口内的偏移没有跟着 DPI 放大**。`set_ime_composition_rect`（win32u/input.c）把窗口原点换成了屏幕的真实像素，程序给的坐标却还是
   它自己的单位。不声明 DPI 的程序在 Retina 下只算了一半。日志里的 816,646 正好是「原点 388,293 × 2 + 光标 40,60 × 1」。
2. `ImmSetCandidateWindow` 只记下来，没有告诉 Mac 驱动（imm32/imm.c）；系统光标没显示时也不告诉（`NtUserSetCaretPos`）。
3. 程序什么都没说时，用的是初始值 0,0。真 Windows 会放在窗口附近，具体规则没查。
4. 第一个字母送进输入法时，macOS 马上就问位置，那时程序还没收到「开始组字」。后来位置变了，驱动没有通知 macOS
   （`macdrv_SetIMECompositionRect` 只存值）。横向一直停在左边，推断是输入法只在开头取一次，没证实。
5. 存的是屏幕坐标，程序报完以后窗口再移动就过时了。

上游 Wine 主分支（2026-12-12）的 `ImmSetCompositionWindow` 和 `set_ime_composition_rect` 也只有这两个入口，没有逐行比过其他部分。

## 改法（补丁 0011，2026-12-13 在 Wine 里跑过：没过关）
win32u 记住程序最后说的位置，每个按键送给输入法之前重新算一次（[ADR 0134](../adr/0134-ime-position-before-each-key.md)）。照下面验证，全对才进 k8。
**2026-12-13 实测**（ADR 0134「实测：Wine 里」）：没有哪种再跑到屏幕角落，但 `comp`、`cand`、`caret` 偏到光标左上方 36 点，
`custom`、`plain` 在光标下面 130 点，`comp` 比补丁前差。下一步看补丁送给 macOS 的矩形。

| 做法 | 现在 | 应该变成 |
|---|---|---|
| `edit` | 光标正下方 | 不变 |
| `comp` | 408,366（碰巧看着对） | 光标正下方，横向差不超过 30 点 |
| `custom` | 横向在屏幕最左边 | 第二次组字起在光标正下方；第一次看 macOS 跟不跟着挪 |
| `cand`、`caret` | 屏幕左上角 | 光标正下方 |
| `plain` | 屏幕左上角 | 窗口左下角旁边 |
| `off` | 字母原样给程序 | 不变 |

每种再各试一次：打字前把窗口拖走；DPI 96 和 192。

macOS 那一边用 `ime-position` 单独测（不经过 Wine）：什么时候来问位置，位置变了候选窗口跟不跟着挪。
2026-12-13 测了前 3 种（[ADR 0134](../adr/0134-ime-position-before-each-key.md)「实测」）：**候选窗口的横向位置定在一次组字的第一次问**，
之后说「变了」只会竖着挪。第一个字的位置答错，整次组字候选窗口都横在屏幕最左边。

## 影响谁
- SDL 写的游戏（源码 `SDL_windowskeyboard.c`）两种都调用，受第 1、4、5 条影响。
- 现在的 Chromium 主分支里只剩 TSF（另一套文字服务接口），没有 IMM32 的代码；在 Wine 里会落到哪一类**还没测**，准备用官方 Electron 测。

## 还没测
- 32 位程序：试了五次都没有结果。程序自己以为在前台（`GetForegroundWindow` 是它），可是 macOS 的前台不是它，送按键的工具就停了。
  64 位的同一个程序没有这个问题。32 位的经过 `start.exe /exec` 启动，是不是这个原因还没查。
- Chromium、Electron 界面，真实游戏的聊天框，其他输入法（五笔、日文、第三方），麦克风。

## 怎么重跑
```bash
tools/ime-probe/build.sh
```
自动跑几种做法（等电脑空下来、每种之间有人动就停，结果在第二个参数的文件夹里）：
```bash
tools/ime-probe/run-modes.sh <环境> <结果文件夹> edit comp custom cand caret plain off
```
手动跑：
用 Keainie 打开 `target/ime-probe/ime-probe-x86_64.exe <模式> 20`，再对它的进程号运行
`target/ime-probe/ime-keys <进程号> nihao :wait :show :space`。先把 Mac 的输入法切到简体拼音，终端程序要有「辅助功能」权限；目标不是探针、或者窗口不在前台时，它不发按键。

测 macOS 那一边：30 秒没人动电脑以后运行，约 20 秒自己结束。
```bash
open -W --stdout target/ime-probe/position.txt target/ime-probe/ime-position.app
```
