# 停两回环境，子进程还在存盘（B142⑯，2026-12-27）

> 以下为旧提交 `70fc2c63` 的 self-d-013 记录。第二批复验另列。

[ADR 0320 第四条](../adr/0320-one-home-per-environment.md) 要求程序自己走了也要等替它存盘的帮手。
原先只有这次叫停的进程记得谁开的谁。按 [0356](../adr/0356-saving-helper.md)，帮手自己留一把随打开释放的锁。
第二次叫停时即使找不到原来的父程序，也能继续问它最近是否写过文件。

## 离线复现

在本工作树上，父子各打开一次临时表，再关父程序那份。已经加上帮手记号、还没改叫停端时，x86_64 的输出是

```text
test leaving::tests::stopping_again_waits_for_a_busy_helper ... FAILED
要问它还在不在写
```

共享表另有一处漏人。aarch64 上去掉帮手记号，只用两个打开，各锁一格，先登记 30 再登记 20。
分别问都在，列举只答 30。原来每回只查刚才答的那一段之后，之前的就漏了。这个例子用的是表内编号，没有操作对应的系统进程。

```text
test shared::tests::everyone_includes_later_smaller_numbers ... FAILED
  left: [30]
 right: [20, 30]
```

改后两架构都验了乱序、相邻编号、帮手再开帮手、原来那份打开关闭后编号重用。x86_64 另验两次新建叫停状态、重开表读取帮手记号、
五秒边界和自己开窗。分组题另验多层、相邻的两家、独立命令行和后来发现窗口。用模拟的忙碌答复和传入的时间，未发送信号。
底座 fmt 和两架构全目标 Clippy 禁警告通过。宿主选 shared::tests、child::tests、calls::parting::tests 和两道新 leaving 题，跳过强停子进程及其配套入口。nt 选 session::tests。

| 架构 | base-host | base-nt |
|---|---|---|
| aarch64 | `29 passed; 0 failed` | `4 passed; 0 failed` |
| x86_64 | `31 passed; 0 failed` | `4 passed; 0 failed` |

## 沙盒外验收

在允许底座跨进程通信的 Mac 仓库根，用配套 rt 和 MinGW 跑两格。每格独立 C 盘，屏幕在内存里。
只编过脚本用的 64 位 leave-state.c，脚本过 bash -n 和 shellcheck。判卷函数另喂 180 行和 20 行带回车换行的记录，均通过；
两组各六份改坏的记录均被拒绝，含缺行、重号、重复行、末尾缺 DONE。没有在沙盒里跑实际父子进程。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/helper.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home"
mkdir "$KEAINIE_HOME"
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
bash tools/nt-answers/leave-states.sh "$CARGO_TARGET_DIR/x86_64-apple-darwin/debug/keainie-base" "$PWD/rt/lib/wine/x86_64-windows/ntdll.dll" "$work" 存盘帮手
~~~

第一格父程序先退出，子进程每 100 毫秒写一行，写 18 秒。头一回普通停应答 `2 silent`，十秒后仍在，第二回普通停等它写完，逐行核对 0～179 和 DONE。
第二格写两秒就睡着，核对 0～19 和 DONE，还要能收掉它。两格都应报「对」，最后「一共 2 格」。
另需验 32 位程序、父进程晚开窗口和强停交接。B142⑰ 里子进程尚未登记的空当仍在。
