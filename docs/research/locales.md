# 地区：名单上没有的名字、常用地区的格式、en-CN 这种用户

DevToys（.NET 8）一开就退：它的语言表里有 `sr-SP`，真 Windows 认，我们答错误 87，.NET 抛 `CultureNotFoundException`。
顺着问下去是三件事，都在 kernelbase（补丁 0824），C 库一处（补丁 0825），底座一处。

## 名单上没有的名字

写法合规就认，编号一律 0x1000。题 [localename.c](../../tools/nt-answers/localename.c)，真 Windows Server 2025 问了五十多个名字各六十几项，外加一百来种写法。

- **写法**：第一段是 2、3 个字母的语言（1 个字母的后面得有别的）；接着可以有四个字母的文字、两个字母或三位数字的地区；
  单个字母开头的是扩展，每段 1 到 8 个字母数字。下划线当减号。`en-USA`、`en-abc`、空的段都不认。
- **名字**：语言小写、文字头一个大写、地区大写、别的全小写。显示名 `Unknown Locale (sr-SP)`，语言 `Unknown Language (sr)`，地区 `Unknown Region (SP)`。
- **格式照谁的**：从后往前一段一段去掉，在名单里找；带文字的去掉文字再找一遍（`zh-Hans-TW` 照 `zh-TW`）；只剩语言的照它的默认地区；
  没见过的语言照不分地区的。ResolveLocaleName 也是这个次序，但不收没见过的语言。
- **和钱有关的照地区码**：`en-CN` 的货币是 ¥、CNY，国家号 86。GetCurrencyFormatEx 却用 ¤，真 Windows 就是这样；用户自己的地区才用 ¥。
- **按编号问 0x1000**：答的是这个进程头一个用过的。
- 名单上的别名（`zh-Hans-CN`、`de-DE-u-co-phonebk`）答本来的编号。以前漏出一位内部记号，答 0x80000804。

用过的名字留在进程里，不放。一个约 1 KB，放在单独一块地址里（先占 8 MB，用多少提交多少）；满了答不认识。

## 常用地区的格式

题 [localefmt.c](../../tools/nt-answers/localefmt.c)：59 个地区各 73 行（名字、数字、货币、日期、时间、历法、比较、大小写）。
我们的 `locale.nls` 从 Unicode CLDR 来，真 Windows 有自己的习惯：`de-DE` 短日期 `dd.MM.yyyy`（CLDR 是 `d.M.yyyy`）、阿拉伯语的日期里没有
看不见的方向字符、百分号前空不空格、月份缩写带不带点。不一样的 739 项写在 `locale_fixes.h`，每一项都是上面那道题问回来的，没有用微软的数据文件。
用到哪个地区才改哪个；只写语言的（`de`、`zh-Hant`）跟着它的默认地区改。

保加利亚有意没照：2026 年 1 月起用欧元，那版 Windows 还是列弗。

## 用户的地区是 en-CN

Mac 上「英文界面、地区中国」的首选语言是 `en-CN`，以前程序看到的是 en-US：美元、美国。
真 Windows 上这种用户（[userlocale.c](../../tools/nt-answers/userlocale.c)）：地区名 en-CN，编号 0xc00（LOCALE_CUSTOM_DEFAULT），界面语言还是 0x409，
货币 CNY，地理位置中国。现在一样了。做法是 Wine 原有的：NtQueryDefaultLocale 答 0x1000，名字放在环境变量 `WINEUSERLOCALE` 里，底座每开一个进程都补上。

**只对英语这么做。** `zh-Hans-US`（在美国用中文）照旧交 0x804：0xc00 里看不出是哪种语言，只认编号的程序会当英语，中文界面就没了。
真 Windows 上设成那样也会这样，可那里的人一般不会设成那样，Mac 上在国外的人个个都是。

C 库跟着改了一处：`setlocale(LC_ALL, "")` 答 `Unknown Language (en)_Unknown Region (CN).1252`，这个名字要能再设回去，不然 C++ 的 `std::locale("")` 抛异常。

## 首字母大写

LCMAP_TITLECASE 以前答没做。题 [titlecase.c](../../tools/nt-answers/titlecase.c)：标点、空白、控制字符隔开词，撇号不隔（`Don't`）；
数字不算字母（`1st` 变 `1St`，`abc123def` 变 `Abc123def`）；后面的字母个个大写的词不动（`USA`）；`ǆ` 这种变 `ǅ`。

## 量

| 题（两种位数一样） | 行 | 改前 | 改后 |
|---|---|---|---|
| localefmt | 4307 | 3383 | 4260 |
| localename | 3891 | 691 | 3826 |
| titlecase | 942 | 3 | 875 |
| userlocale，用户 en-CN | 34 | 15 | 29 |
| 查 DevToys 时的那道（九个名字） | 100 | 48 | 100 |

.NET 8.0.22 的运行时直接开：`sr-SP`、`en-CN`、`zh-US`、`xx-YY`、`en-US-x-abc` 都建得出，用 ICU 和用系统接口两种都是；用户 en-CN 时 `CurrentCulture` 是 en-CN、`RegionInfo` 是 CN。
开空程序、GetLocaleInfoEx、CompareStringEx、GetDateFormatEx 改前改后没有分得出的差别（来回三遍，差在抖动里）。

## 没对上的

- **自带的 Mono 不认**：.NET Framework 的程序建 `sr-SP` 还是抛异常。地区表编在 Mono 自己里头，不问系统，我们也不编 Mono。真 .NET Framework 是认的。
- **回历**：`ar-SA` 默认用乌姆库拉历，真 Windows 短日期答 `18/09/47`，我们答公历。要做历法换算。
- **别的历法的格式**（日本、泰国、台湾这些历法的日期写法）：来自 locale.nls 的历法表，38 行，没改。
- **线程的界面语言**：SetThreadPreferredUILanguages 我们收下不照办，真 Windows 会挑、会答回来，5 行。这是另一件事。
- 59 个以外的地区（`zh-SG`、`zh-MO`、`en-029`……）没有逐项比，几处格式不同；`sr-Cyrl-CS`（0xc1a）名单里没有。
- titlecase 剩下的 67 行是两边 Unicode 版本不同（格鲁吉亚字母、小写罗马数字），不是规则。
- userlocale 不一样的 5 行：答题那台机器登录时定的线程地区是 en-US，注册表里写死了美元和美国国家号。
