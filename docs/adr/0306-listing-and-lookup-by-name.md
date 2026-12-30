# 0306 按名字查一个文件时不再把整个文件夹比一遍

- 状态：已采纳
- 日期：2026-12-18
- 相关：[0305](0305-first-target-measurements.md)（目标清单第一次量）、[0255](0255-remember-records-by-change-time.md)（列文件夹时记过的属性不再问）

## 背景

ADR 0305 量出：7-Zip 26.06 的 7z.exe 在底座上解压 43 MB、5344 个文件要 10.6～10.8 秒，Mac 原生 `7zz` 0.51 秒，默认运行时 4.81 秒。
带计数的底座看 `NtQueryDirectoryFile` 1 万次 5.7 秒（每次 0.56 毫秒）、`NtCreateFile` 2 万次 2.4 秒。7-Zip 解出每个文件以前用确切的名字
查一次在不在（`FindFirstFile`），再新建它；两样底座都把整个文件夹（几百项）走了一遍。

## 量出来的（下结论前先看取样，不猜）

1. 第一步只改「对不上条件的不取信息」（读文件夹的一边先比名字，再 `fstatat`、查属性记录）：10.7 → 8.9 秒，列目录每次还要 0.4 毫秒。
   取样（`KEAINIE_BASE_PROFILE`，`module-share.py --by=symbol`）：`Cursor::matches` 占 31.8%，`__getdirentries64` 12%，`Sharing::take` 8.7%。
   原来比名字时每一项都先大写、再填一张通配符的表（条件长 × 名字长），这才是大头。
2. 第二步：条件里没有通配符（`*`、`?`、`<`、`>`、`"`）就是这一个名字（文档 `ZwQueryDirectoryFile` 的 FileName：给了名字只答那个文件，
   有通配符才答多个）。大写一个字换一个字、长度不变，所以长度不同的先不要，长度相同再比大写，和填表的结果一样。8.9 → 4.9 秒，
   列目录每次 0.12 毫秒。
3. 第三步：新建文件时 `locate` 按原样找不到，就把文件夹读一遍、一个个不分大小写比（`entry`）。Mac 的 `pathconf(_PC_CASE_SENSITIVE)`
   （`man pathconf`：1 分大小写、0 不分）能问这块盘；不分大小写的盘（APFS 默认）按原样找不到就是没有，不再读文件夹。4.9 → 4.25 秒。

| 7-Zip 26.06 解压（43 MB、5344 个文件） | 秒 |
|---|---|
| Mac 原生 `7zz` | 0.51 |
| 默认运行时（Wine k7） | 4.81 |
| 底座，改之前 | 10.6、10.8 |
| 只不取信息 | 9.54、8.86、8.85 |
| 加上没有通配符的快路 | 5.52、4.84、4.92 |
| 加上不分大小写的盘不读文件夹 | 4.82、4.21、4.27 |

压缩同一个文件夹 5.69 → 5.3 秒（Mac 原生 5.49）。每次解出来都和原来 `diff -r` 一模一样，中文文件名对。

## 决定

- `base_nt::listing::Cursor::ask` 交给读文件夹那一边一个「这个名字要不要」；宿主的 `entries(keep)` 先比名字，对不上的不 `fstatat`、
  不查属性记录、不交。交回来的游标还会再筛一遍。
- `Cursor::matches`：没有通配符时比长度、再比大写。
- `files::entry`：盘不分大小写时按原样找不到就答没有；分大小写的盘照旧一个个比。问不出来的当分大小写。
  不分大小写的 APFS 和 Windows 的大写表不完全一样（`ß` 这类）：以前用 Rust 的 `to_uppercase` 比，`STRASSE` 会对上 `straße`，
  真 Windows 不会；现在交给 APFS，这一类更接近 Windows。没有问过真 Windows 这些边角。
- 测试先写：`listing` 的 `reading_is_told_which_names_to_keep`（确切的名字只要那一个，通配符、`.`、没给条件），宿主的
  `listing_hands_back_only_the_names_kept`、`case_insensitive_folders_are_known`（`pathconf` 问出的和真的试一下一样）。
  故意弄坏四处：游标照旧全要、宿主不管要不要都交、快路不大写、`pathconf` 弄反，都抓到。

## 还剩的

剩下 4.25 秒里（取样）：读目录 `__getdirentries64` 约 20%（列目录本身要读，7-Zip 每个文件查一次），共享方式表
`Sharing::take` 加 `Shared::put` 约 21%（跨进程的表是开放寻址，删掉的项留着，找的时候要走过去），`locate` 每走一层 `lstat` 加 `stat`
各一次约 15%。下一轮挑一样。7-Zip 的图形界面在底座上崩（ADR 0305，困难地图）还没修，所以清单上底座 7-Zip 还是 1 档。

## 后来（2026-12-28，B173）

据第四十一批题和[三种目录项的对照](../research/listing-once.md)，宿主读盘、补挂载点和列链接本身时都按本次条件筛选。
这些结果交给 `Cursor::ask_filtered`，游标不再重复匹配。允许交回整个目录的 `Cursor::ask` 仍在排序前筛一遍。
