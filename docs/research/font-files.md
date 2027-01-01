# 自己翻字体文件的程序

2027-01-01。Ruffle 的中文菜单一个字都没有，日志写着「Failed to register … Microsoft YaHei: no unicode fonts found!」。

## 现象

问系统要字体的程序（GDI、DirectWrite）我们早就答得像 Windows。可是很多程序不问系统，自己把 `C:\Windows\Fonts` 里的文件一份份翻开，
照文件里写的名字认：Rust 的 [fontdb](https://github.com/RazrFalcon/fontdb)（egui、Bevy、Lapce、Slint、Ruffle 用它）、Python 的 matplotlib、不少游戏引擎。
那个文件夹里我们摆的是链接，`msyh.ttc` 打开来是冬青黑体，里头写的名字还是「Hiragino Sans GB」，于是它们说没有微软雅黑。
写死路径 `C:\Windows\Fonts\simhei.ttf` 的程序开得到，但读出来的名字、粗细、行高也不对。

## 真 Windows 的答案

`tools/nt-answers/twenty/fontfiles.c`，Server 2022、2025、2025 的 32 位三台：四十三个文件有哪些，里头几个字体、各叫什么、别的语言里叫什么、
粗细、几个标志、行高，登记表里登记成什么名字。登记表是一个文件一条，名字是里头每个字体的全名用「 & 」连起来。

## 做法

- 照名字开 Windows 自带的那些文件时，在本机现拼一份：字形照抄 Mac 上顶替它的那个字体，一个字节不动；名字、粗细、标志、行高照真机的数写
  （`base/crates/nt/src/renamed.rs`、`renamed.tsv`）。拼好放在家里的 `fonts` 文件夹，链接改指着它。
- 只在头一回开那个文件时拼。多半的程序只问系统，一份也不拼。整个文件夹翻一遍的程序头一次多花 1.3 秒，二十七份一共 188 MB；以后没有开销。
- 原来那个字体里的版权、设计者、许可说明留着。拼出来的只在这台 Mac 上，不进仓库、不随包发。
- 登记表照真机写。以前「微软雅黑」登记在 `Hiragino Sans GB.ttc` 名下，从登记表找文件的程序（播放器的字幕）也跟着对了。

## 结果

名字 56 行里 40 行一样，粗细和行高 42 行，登记表 36 行里 27 行。不一样的几乎都是我们没有的字体（见下）和三台真机自己就没有的文件。
Ruffle 换成简体中文，菜单和设置页的字都画得出来。

## 还差

- 没有人顶的：Calibri、Cambria、Lucida Sans Unicode、Segoe UI Variable、Cascadia Mono、MingLiU-ExtB。前两个有开放许可、宽度一样的（Carlito、Caladea）。
- `seguiemj.ttf` 没改名，照旧是苹果的那份（一份 190 MB，不值得再抄一遍）。
- 楷体、仿宋的文件拿宋体顶：Mac 上那两个字体要用户自己在字体册里下载，装了就用它们。
