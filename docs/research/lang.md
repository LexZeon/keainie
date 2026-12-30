# 底座界面文字和地区格式（B211，2026-12-27）

按 [ADR 0213](../adr/0213-ui-text-in-replaceable-language-files.md) 查每份原表，改前中英文各 126 键，其余 28 份各 17 键。
补译 28 × 109 = 3052 处，打开方式框另搬 3 键到每份。当轮 30 × 129 = 3870 条。第四批再加网页确定按钮，现有 30 × 130 = 3900 条。取舍和出处见 [ADR 0374](../adr/0374-lang.md)。

## 文字和宽度

第一轮在旧树按字符估宽，测试实录如下。前三个按钮是预警，没有观察真实窗口。

```text
共 3055 处，缺 3052 键
de base.panel.drive 太长
el base.panel.drive 太长
ar base.panel.drive 太长
```

缩短这些译文后，面板按 fittingSize 分配宽度。测试改用 Core Text 的系统字体量 13 点文字，计入连写和回退字体。
C 盘按钮宽 140～240 点，文字最多 200 点。类型选择用剩余宽度，两侧相隔 5 点。另测短、长和需要取整的三种宽度的左右坐标。
可折行的说明按 4 × 320 点预警。虚拟 PDF 打印机按微软 DEVMODEW 的 dmDeviceName 限 31 个 UTF-16 码元。
程序提供的标题和命令行没有固定显示宽度。所有文字都查缺键、空白、英文照抄和占位符的编号及重复次数。只有不含字母的纯参数和分隔符允许原样相同。
反例含重复编号、坏编号、少参数、英文按钮、缺键、宽字符和 16 个占两个码元的表情。未做全量母语审校。

## 地区格式

[小题](../../tools/nt-answers/lang.c) 用系统接口 icu.dll，输出来自随包 ICU 79.1 的 [CLDR 49](https://github.com/unicode-org/cldr/tree/release-49/common)。
[样本](../../tools/nt-answers/lang/cldr49.tsv)按顺序为语言、地区、2024-02-29 的短日期、日期模式、小数 1234567.891、负金额、正金额。
第一行由 ulocdata_getCLDRVersion 读出。每种语言取一个地区，不代表这种语言只有一种地区习惯。此表按 [Unicode License v3](../../tools/nt-answers/lang/LICENSE) 分发。
与 ICU 版本有关，和 [Windows 2025 答案](../../tools/nt-answers/icu/icu.windows-2025.txt)分开。

宿主初测短日期、数字和负金额，84/90 一致，以下列出全部差异。空格一栏指 U+00A0。之后还加测了正金额。

| 地区 | 宿主原值 | CLDR 49 |
| --- | --- | --- |
| cs-CZ | 29.02.2024 | 29.02.24 |
| id-ID | 29/02/24 | 29/2/24 |
| ko-KR | 2024. 2. 29. | 24. 2. 29. |
| id-ID | -Rp1.234.568 | -Rp 1.234.568 |
| ms-MY | -RM1,234,567.89 | -RM 1,234,567.89 |
| ja-JP | -¥1,234,568 | -￥1,234,568 |

宿主按 ICU 的日期模式、货币符号和间距修正。30 个地区各比 4 栏，方向标记和空格也逐字比，120/120。
两个位数的小题各 31 行，去掉回车后 cmp 一样。跨进程放句柄在沙盒内报错，没测跨进程。
随系统的 Foundation 数据会变，换系统若有差异要重跑，保留原始差异再决定。

## 复测

在仓库根目录，准备好底座运行时 rt。脚本在本轮工作目录，使用独立工作目录时也可以用 tools/nt-answers/small.sh 传入底座、运行时和临时目录，最后加 lang.c。

```bash
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
mkdir -p "$CARGO_TARGET_DIR"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
export TMPDIR="$CARGO_TARGET_DIR"
export KEAINIE_HOME="$(mktemp -d "$CARGO_TARGET_DIR/lang.XXXXXX")"
(cd base && cargo test -j 3 --target x86_64-apple-darwin -p base-host --lib -- texts::tests nls::format cocoa::panels --test-threads=1)
bash night-tools/small.sh lang.c
```

下面只供沙盒外的桌面验收，先用上面的脚本备好 target-cx/bin。在两种语言下分别选文件类型、切 C 盘、取消或给新文件命名。
检查路径内的数字和后缀、菜单项标记、默认和取消按钮。程序坞有多窗口时核对标题和选择结果。无响应表单见[交互题](hangs.md#复测)。
只用临时环境，退出后清理本轮生成的测试目录。

```bash
make -j 3 -f base/tests/panels.mk probe
for language in ar-EG he-IL; do
  env -u KEAINIE_BASE_HEADLESS -u KEAINIE_BASE_PANEL_TEST KEAINIE_LANGUAGE="$language" KEAINIE_BASE_RT="$PWD/rt" \
    target-cx/bin/keainie-base --ntdll-start "$PWD/rt/lib/wine/x86_64-windows/ntdll.dll" "$PWD/target-cx/panels-x86_64.exe" wsave 512 silent
done
```

## 网页按钮和 Win32 格式

2026-12-28。按苹果 WKUIDelegate、[NSView.userInterfaceLayoutDirection](https://developer.apple.com/documentation/appkit/nsview/userinterfacelayoutdirection) 和 NSAlert.layout，
默认表单用新键 base.ok 和已有的 base.open.cancel。阿拉伯语和希伯来语仍从右起。装库、取译文和调用时都不持有初始化锁。
新版网页库若没从宿主拿到按钮名，按无法显示表单处理。离屏时的取消、由程序处理的表单和网页原文不变。

微软的 [GetDateFormatEx](https://learn.microsoft.com/windows/win32/api/datetimeapi/nf-datetimeapi-getdateformatex)、
[GetNumberFormatEx](https://learn.microsoft.com/windows/win32/api/winnls/nf-winnls-getnumberformatex) 和
[GetCurrencyFormatEx](https://learn.microsoft.com/windows/win32/api/winnls/nf-winnls-getcurrencyformatex) 允许指定地区。
[langfmt.c](../../tools/nt-answers/langfmt.c) 固定公历日 2026-03-07 和 1234567.89，问默认和 30 个指定地区。
[核对程序](../../base/tests/lang.py)只查年月日顺序、拉丁数字分组、小数点、正金额取整和符号存在，不要求 Win32 的货币布局与 ICU 一致。

Wine 的 tools/make_unicode 用 CLDR 48 制表时把窄空格换成 U+00A0。[CLDR 49 的法语分组](https://github.com/unicode-org/cldr/blob/release-49/common/main/fr.xml)和[现有样本](../../tools/nt-answers/lang/cldr49.tsv)都是 U+202F。
[0518](../../base/wine-patches/0518-kernelbase-fr-group.patch)只恢复 fr-FR 数和金额的默认分组，保留用户覆盖。没有改变欧元符号前的空格。
本轮实测只有法国这一行改变。Windows 各版本的确切码点与 ar-EG、he-IL 的货币方向符另问[真机](questions-for-windows.md#langb211)。
