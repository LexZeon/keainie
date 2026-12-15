# 0260 到处都在用的核心函数：出错带类型，打印的地方照用户的语言说

- 状态：已采纳
- 日期：2026-12-14
- 相关：[0213](0213-ui-text-in-replaceable-language-files.md)（界面文字放进能换的语言文件，这是第二十一轮）

## 背景

`keainie_core` 拿不到语言文件。前几轮搬核心库的字用的办法（共享盘、环境配置）：模块里放一份 `Words`，默认是中文原文，
函数加一个 `_with` 版本收字，命令行调用的地方传 `texts::xxx_words()`。这对调用处少的模块合适。

`paths.rs`（目录布局）的 8 句不一样：`validate_name`、`check_managed_path`、`Home::ensure`、`Home::env_dir` 这些
在别处被调用一百多处（`env_dir` 64、`check_managed_path` 28），还跨了 `keainie-wine`。一个个加 `_with`、把字传下去，改动大、容易漏。

## 决定

到处都在用的核心函数，出错带类型，在打印的地方换字：

1. `paths.rs` 的出错都是 `PathError`（9 种：没有 HOME、KEAINIE_HOME 为空、根目录、不在管理目录下、要在管理目录内、
   符号链接、检查失败、名字不合法、建文件夹失败）。`PathError::say(&Words)` 照给的字说；`Display` 照 `Words::default()`
   （中文原文），和以前一字不差，没走命令行的（测试、别的 crate）照旧。检查、建文件夹失败时 Mac 说的原因放在 `source`，
   出错链里跟在后面，和以前 `with_context` 的样子一样。
2. 命令行的 `texts::error_text(&anyhow::Error)`：和 anyhow 的 `{:#}` 一样把出错链用「: 」接起来，链里认得的带类型的出错
   照语言文件的字说，别的原样。命令行打印出错的 9 处（`main.rs` 4、`steam.rs` 2、`mcp.rs`、`post_install.rs`、`disc.rs`）
   都换成它。外面再包的 `context` 不影响：出错链里能找到原来那个 `PathError`。
3. 以后再有到处都在用的核心函数要搬字，照这个办法：在 `PathError` 旁边加一种带类型的出错，`error_text` 里多认一种。
   调用处少的照旧加 `_with`。`tools/locale-move/move.py` 列键的时候顺便数源文件里每个 `pub fn` 在别处被调用几处，好定用哪种。

## 结果

- 英文里 `env create bad/name`：`Error: Invalid name “bad/name”. Use up to 64 ASCII letters, …`；`KEAINIE_HOME` 为空、
  环境文件夹是符号链接也说英文。中文和以前一字不差（测试逐句比）。
- 测试：核心库里 6 种出错能拿到类型、照中文原文说、给了字就照字说，检查失败带 `source`；命令行从 `env create`、`env list`、
  `env delete` 三条路进去，中文、英文各比一次，英文里没有中文。把 `main.rs` 打印出错那一处改回 `{e:#}`，测试抓得住。
- T-270 表还剩 27 个键：pe.rs 8、winpath.rs 8（调用 18 处）、regfile.rs 6、lnk.rs 4、runlog.rs 1。

## 后来

- 2026-12-14：第二个带类型的出错 `winpath::WinpathError`（盘符和数据文件夹，8 种，ADR 0213 第二十二轮）。`error_text` 改成
  `error_text_in(出错, 语言表)` 的一层薄壳，认得的类型一个个往下比；测试直接拿一份英文的语言表比，不用整个进程换语言。
- 2026-12-14：第三个带类型的出错 `lnk::LnkError`（读快捷方式，4 种，ADR 0213 第二十三轮）。不带路径的两种（内存里的太大、不是快捷方式）
  也带类型，命令行打开坏的快捷方式时照样照用户的语言说。
- 2026-12-14：第四个带类型的出错 `pe::PeError`（读程序头，8 种，ADR 0213 第二十四轮）。出错链有两层的（认不出 → 哪一处不对）
  两层都是 `PeError`，`error_text` 一层层换，英文里两层都是英文。
