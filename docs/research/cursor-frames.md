# 动画光标没播到的帧（B186）

三帧按 2、0、2 播放，销毁后剩下的位图从 3 张降到 0 张。复查 [B186 的播放改动](cursor.md)时找到，旧表只沿步序收尾。没有证据表明泄漏始于新增播放的那次提交。

## 依据和门槛

微软「DestroyCursor」要求释放自建光标占的内存，真机 [Window/icon_after_destroy、cursor_destroy_system](../../tools/nt-answers/window/windows-2025.tsv)区分销毁和共享。[ADR 0287](../adr/0287-cursor-and-icon.md) 约定由 user32 创建位图，成功后交底座。核过工作树里 Wine 的接口，失败时 user32 自己回收整批。

先写 [GDI 入口测试](../../base/crates/host/tests/gdi.rs)。三帧各有彩色图、预乘图和掩码，先用 NtGdiExtGetObjectW 确认九张都在。交给光标后用到的两帧要能读，销毁后九张必须都读不到。交付失败不接管。达不到就不收。

## 复查

- [光标表](../../base/crates/nt/src/cursor.rs)只给步序出现的帧分句柄。1 号帧没有句柄，销毁时原本找不回。现在成功后放开锁，按实际分配的帧找出多余位图，交[宿主](../../base/crates/host/src/calls/cursor.rs)立即删。共享光标也不长期留这部分。没给步序的静图保留第一帧。
- 第一版通过了九张互相独立的题。加共用掩码的题时，接收后读掩码却答 0。按宿主 GDI 表的格号排除仍在用的位图，同时去重。短句柄和完整句柄指向同一格时也保留。表只够再分一个子句柄时，第二个分配失败，单测确认头一个已撤销、父句柄仍空。
- 4096 是底座一次读帧的原有上限。原来截到 4096 后报成功，尾部的位图也没人收。现在超限整批退回，代价是这类大文件不能再只装前段。这是本地资源限制，没当成 Windows 的上限。步序仍最多读 4096 步。

## 记录

以 fac8ea6d 为起点，2026-12-28 在本机 Apple 芯片 Mac、同树 rt、无窗口单屏下顺次测。没有采集其他进程的负载。左边是改前实测，右边是改前定的门槛。改后两架构同一断言都通过。

```text
  left: [0, 3, 0]
 right: [0, 0, 0]
test animated_cursor_releases_even_skipped_bitmaps ... ok
test cursor_frames_transfer_all_or_none ... ok
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

两种位数跑 [cursoredges.c](../../tools/nt-answers/cursoredges.c)，原题和 `--skip` 各一次。以下两种位数相同。颜色按 COLORREF，原题红蓝红，跳过第一张后三次蓝。每批成功建、删 32 次。借来的 GetGuiResources 报 120（未实现），不能据此判定 GDI 数量。对象回收只由上面的入口测试核对。

```text
Ani/draw	1 1/0000ff 1/ff0000 1/0000ff
Ani/draw	1 1/ff0000 1/ff0000 1/ff0000
Ani/gdi ?/120 done=32 ?/120 done=32 ?/120
```

## 重跑

在根目录用 Bash。原先的测试二进制若积得多，先确认 target-cx 有余量。两个架构各 39 项 nt、7 项 host 和 8 项 GDI，x86_64 另有一项窗口入口。

```bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/ani.XXXXXX")
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
(
  cd base
  cargo fmt --all --check
  for arch in x86_64 aarch64; do
    cargo clippy --offline -j 3 --all-targets --target "$arch-apple-darwin" -- -D warnings
    cargo test --offline -j 3 --target "$arch-apple-darwin" -p base-host -p base-nt --lib -- --test-threads=1 cursor:: caret:: menu:: gdi::
    cargo test --offline -j 3 --target "$arch-apple-darwin" -p base-host --test gdi -- --test-threads=1
  done
  cargo test --offline -j 3 --target x86_64-apple-darwin -p base-host --test windows -- cursors_follow_windows --test-threads=1
)
rm -rf "${d:?}"
```

PE 按[上轮重跑](cursor.md#重跑)摆同版 bin 和 rt，编 edge.exe 后另跑 `run_cursor_probe "$d/edge.exe" --skip`。跨进程服务被沙盒拒绝，本题只查本进程。未目测 Mac 播放。真机是否接受只用第二帧、读出的颜色和 GDI 计数见[补问](questions-for-windows.md#self-a-001b186)。
