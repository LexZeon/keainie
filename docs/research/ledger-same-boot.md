# Mac 没重启，注册表账本却只抄到一半（B137⑤）

[ADR 0318 第 1、4、6 条](../adr/0318-one-registry-as-a-ledger.md)规定，一笔写完才公布账尾，只有完整的改动树能代替前账，丢掉坏尾前要留原件。
[regshare.c 的真机答案](../../tools/nt-answers/regshare/windows-2025.tsv)里，child_reads、child_writes 和 died 记录了一个程序写的值在另一个程序里读到什么。
这里测的是底座自己的文件格式。Windows 没有这本账，不从这些测试推断 Windows 怎么修坏文件。

## 复查了哪里

[上次断账测试](ledger-recovery.md)在打开前改了开机号。复查 62bdaed8 时保留原来的号，只在所有使用者都关掉以后，给下一次打开一份不完整的文件。
过去只要开机号相同，就直接信首页。读不到完整尾段时，连前面写好的那几笔也没交给注册表，账本却已记为读完。树尾在账尾之后时，会倒着算剩下要读的字节数。

在 x86_64 上，改代码前先跑三例，输出 `test result: FAILED. 0 passed; 3 failed`。第一次修完，原三例 `test result: ok. 3 passed; 0 failed`。

| 保持开机号不变，关完再开 | 修前 | 修后检查 |
|---|---|---|
| 写 one，再改 two，文件只少最后一个字节 | `failed to fill whole buffer`，查旧值答 `Err(Status(3221225524))` | 取回 one，账尾从 240 回到 156。副本逐字节等于残本，续写 three，再强制核对仍能读到 one 和 three |
| 压成树，首页的账尾比树尾小 1 | `attempt to subtract with overflow` | 恢复完整树和正确的账尾，没有丢记录，不另存坏账 |
| 首页的树位置指向第二笔普通改值 | 查第一笔答 `Err(Status(3221225524))` | 两个值都能读到，清掉错的树位置 |

## 哪些时候重查

- 独占打开时先看格式、文件长度。有树就看这一笔的头和种类，树尾不能越过已公布的账尾。对不上才重走原来的校验和恢复。要留原件时，副本写好之前不改开机号。开始改首页先撤销旧记号，落盘后才恢复。
- 还有别的使用者时，按写入者公布顺序的反方向看树、账尾、文件长度。这样刚追加的记录不会拿旧的文件长度来比。发现矛盾就让这次接入返回 `InvalidData`，不动文件。原来的启动处理会提示这次的更改不能持久保存。都关掉再开，由独占者核对。
- 正常账本仍止于已公布的账尾。加了一例，树后已经写好一笔但没公布，打开时要读到树里的旧值。另测账尾是 u64 最大值、另一份打开占着共享锁、只读目录建不了副本。建副本失败的原测试现在覆盖开机号相同和不同两种情况。
- 复查极端长度时原诊断把首页记的差额当成实际丢掉的字节，还推断机器没有正常关机。日志改为分别报核对到的位置和首页记的长度。

## 复测

从带有 rt 和 night-tools 的工作目录根运行。最后一条 regshare.c 要在允许跨进程的测试机跑。它对照两种位数各 48 行的真机答案。脚本另建的细账目录看完清掉。

```sh
(
set -e
mkdir -p target-cx
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx" CARGO_BUILD_JOBS=3 CARGO_NET_OFFLINE=true
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
unset KEAINIE_BASE_HOME
work=$(mktemp -d "$PWD/target-cx/ledger011.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work" TMPDIR="$work"
for arch in x86_64 aarch64; do
    (cd base && cargo test --locked --offline -j 3 --target "$arch-apple-darwin" -p base-host --lib hive::tests:: -- --test-threads=1 --skip one_of_many_goes_on_with_what_was_left)
    (cd base && cargo test --locked --offline -j 3 --target "$arch-apple-darwin" -p base-nt --lib registry:: -- --test-threads=1)
done
bash night-tools/small.sh regshare.c
)
```

## 边界

测试只改了临时文件。共享锁用同一进程独立打开两次来测，没有实测跨进程抢锁、真实断电或盘满。
开机号相同且长度、树头都对得上时，不重算整本账的校验。等长内容损坏、只剩预留的零而文件长度没变、正在使用时外部改写文件，都不保证能发现。

## 本轮结果

底座单元测试用临时目录，每次只跑一题。两边都包含六个 `same_boot_` 新例，另扩展了原有的建副本失败测试。

| 目标 | base-host 的 hive | base-nt 的 registry |
|---|---|---|
| x86_64-apple-darwin | `28 passed; 0 failed; 1 ignored` | `40 passed; 0 failed` |
| aarch64-apple-darwin | `28 passed; 0 failed; 0 ignored` | `40 passed; 0 failed` |

x86_64 忽略的是手动计时题。两个目标都按资源限制跳过一次要 400 条线程的题。两边的短文件测试日志都是「底座：注册表的账本只核对到 156 字节，首页记的是 240 字节」，并给出各自的副本位置。

用 `bash night-tools/small.sh reglink.c wowreg.c` 复核接口，三列为题名、得分和原下限。

```text
reglink.c	46	46
reglink.c	46	46
wowreg.c	226	226
wowreg.c	300	300
```

按行计重另比一遍，reglink 两种位数各 46/46。wowreg 64 位 226/232，32 位 300/304。两边均差 MSInfo、SharedDLLs、link_low 和 link_high，64 位另差 native_1 和 native_software_1，与[上轮](ledger-recovery.md)相同。
沙盒日志有「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。没有继续做跨进程题。
