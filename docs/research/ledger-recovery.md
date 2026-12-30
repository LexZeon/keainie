# 注册表账本中断后，旧设置和新写入还能不能读（B137⑤）

[ADR 0318 第 4、6 条](../adr/0318-one-registry-as-a-ledger.md)要求压短后从改动树接着读，断电后只认校验连得上的记录，丢掉坏尾前先留一份。
程序之间能读到写入的值，依据是 [regshare.c 的真 Windows 答案](../../tools/nt-answers/regshare/windows-2025.tsv)里的 child_reads、child_writes、died。
树的位置、预留的零和副本名是底座自己的文件格式。这里用临时文件模拟中断，不据此推断 Windows 怎样修复注册表。

## 复现

在 `base/crates/host/src/hive.rs` 的测试里，写一把普通键、一个值和一把易失键。关了再开，底座丢掉易失键，把旧值压进树。
在树后追加另一个值。保留完整的数据区，只改开头一页的开机记号和树位置，走平时的开门流程。再写第三个值，强制再核对一遍，三个值都要在。

| 模拟的情形 | 修前 x86_64 的输出或现象 | 要检查的结果 |
|---|---|---|
| 树位置指向一笔校验通过的普通改值 | 旧值 `Err(Status(3221225524))` | 从头找回真正的树和后面的改值 |
| 指向账尾后 4 字节的预留区 | `left: 544`，`right: 540` | 零字节不能充当树，下一笔紧接原来的账尾 |
| 树位置是 u64 的最大值 | `attempt to add with overflow` | 加文件页长前检查范围，无效的位置从头核对 |
| 同一进程号先后恢复两份断账 | `left: [16538]`，`right: [16538, 16539]` | 两份副本逐字节等于各自的原件，包括开头那页 |
| 压短前已有同名草稿 | `left: None` | 旧草稿原样留下，压短照常完成 |
| 文件只剩 8 字节的格式记号 | 第一轮修完后补测，副本数 `left: 0`，`right: 1` | 留下原有的 8 字节，再开新账 |
| 目录只读，建不了副本 | 第一轮修完后补测，通过 | 报权限错误，原件逐字节不变，恢复目录写权限后再开能留副本 |

原先检查树只问能不能拆出完整的账。普通的一笔也算，长度为零时拆出来的总长正好也是零。
现在跳过旧账之前还要认出树的标记。核对前不再清掉原页上的记号，抄的是独占着的文件，副本写完并同步以后再动原件。
副本和压短的草稿共用一次排他新建，照 Rust 标准库 `OpenOptions::create_new` 的约定，重名另加序号。旧副本和旧草稿不自动删。

## 复测

在带 rt 和 night-tools 的工作目录运行。单元测试按一次只跑一题，跳过会起 400 个线程的并发题。最后一行小题需要沙盒外的跨进程支持，regshare.c 两种位数各 48 行。脚本另建的细账目录用完后再清理。

```sh
(
set -e
mkdir -p target-cx
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx" CARGO_BUILD_JOBS=3
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
unset KEAINIE_BASE_HOME
work=$(mktemp -d "$PWD/target-cx/ledger.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work" TMPDIR="$work"
for arch in x86_64 aarch64; do
  (cd base && cargo test --offline -j 3 --target "$arch-apple-darwin" -p base-host --lib hive::tests:: -- --test-threads=1 --skip one_of_many_goes_on_with_what_was_left)
  (cd base && cargo test --offline -j 3 --target "$arch-apple-darwin" -p base-nt --lib registry:: -- --test-threads=1)
done
bash night-tools/small.sh regshare.c
)
```

## 本轮结果

在 x86_64 上，修前先跑树位置、重复副本和旧草稿五例，输出 `0 passed; 5 failed`。修完再跑同样五例，`5 passed; 0 failed`。
随后加入副本失败和半页两例，后者复现了原件没留下。修完后的结果如下。

| 目标 | base-host 的 hive | base-nt 的 registry |
|---|---|---|
| x86_64-apple-darwin | `22 passed; 0 failed; 1 ignored` | `40 passed; 0 failed` |
| aarch64-apple-darwin | `22 passed; 0 failed; 0 ignored` | `40 passed; 0 failed` |

arm64 首次显示 `running 0 tests`，原来 hive 只在 x86_64 下编。现在也在测试时编入，正式构建条件不变。x86_64 忽略的是手动计时。
两边都没跑 400 线程题。测试在同一进程内多次独立打开文件，未实测真断电、盘满或跨进程抢锁。只读目录覆盖的是建副本失败。
本轮只处理重新核对账本的路径。没有模拟同一次开机里别的软件改写正在用的文件，也不保证能找回坏掉的记录。

另在沙盒内用 `bash night-tools/small.sh reglink.c wowreg.c` 对照已有的真机答案。下面三列依次是题、得分、原下限。

```text
reglink.c	46	46
reglink.c	46	46
wowreg.c	226	226
wowreg.c	300	300
```

reglink 两种位数各 46 行全对。wowreg 的 64 位卷共 232 行，32 位卷共 304 行。两边都差第 32、40 行和 link_low、link_high，64 位另差 native_1、native_software_1。没有改分视图规则或下限。
日志报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。没跑 regshare.c。
