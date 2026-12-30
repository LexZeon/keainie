# WIC 保存多帧 GIF 时输出空间不足（B234）

据微软 [ISequentialStream::Write](https://learn.microsoft.com/windows/win32/api/objidl/nf-objidl-isequentialstream-write)，要核对实际写入量。
[IWICStream::InitializeFromIStreamRegion](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicstream-initializefromistreamregion)
能把输出限制在另一条流的一段内。在底座里这段用尽时，流会按剩余空间缩减写入量，返回成功。
[帧提交](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapframeencode-commit)和
[编码器提交](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapencoder-commit)若都成功，调用者会以为文件已写完。

## 少一个字节也能复现

[题](../../tools/nt-answers/wmpfail.c)加 `--gif`。三帧分别为 31×19、37×19、37×23，用全局色表，第二帧另写局部色表。
透明色产生控制块，伪随机色号使每帧都跨多个数据子块。第二、三帧分别扩宽和扩高，触发 [0645](bigreview-d.md) 回填。
先完整保存，再从填满 5a 的内存流第 7 字节偏移处划出不同长度的 WIC 子流，直接交给同一套编码步骤。核对两端哨兵和全部内容。

两种位数各自实测相同。容量正好时文件逐字节相符，少一个字节丢掉 GIF 尾标，少两个还丢了结束块。原来即使只放得下一半也说成功。

~~~text
改前
region=4203 hr=00000000 split=0 guards=1 identical=1
region=4202 hr=00000000 split=0 guards=1 identical=0
region=4201 hr=00000000 split=0 guards=1 identical=0
region=2101 hr=00000000 split=0 guards=1 identical=0
改后
region=4203 hr=00000000 split=0 guards=1 identical=1
region=4202 hr=8003001d split=0 guards=1 identical=0
region=4201 hr=8003001d split=0 guards=1 identical=0
region=2101 hr=8003001d split=0 guards=1 identical=0
~~~

## 每个输出位置单独问

用 [JPEG XR 一题](wmpfail.md)的内存流，每次只让一次写入报满、少收一字节仍答成功，或一次定位失败。
加 `--retry` 在帧提交失败时重试，再提交编码器，封尾失败也重试并试建新帧。success 只计首次帧和编码器提交都成功的次数。
split 计帧失败却封尾成功、失败后重试或新建帧仍成功的用例。later 是出错后又写几次。首次探测起点失败时，第一帧仍可顺序输出，
从确实需要回填时算续写。两种位数改前各 31 次短写被当成成功，全部都只有 4202 字节。另两处是已经核数的画布回填，旧版重试会接着写。

~~~text
改前
writes=33 seeks=7 hr=00000000
full cases=33 hit=33 success=0 later=339 refs_bad=0 split=33
short at=33 bytes=4202 expected=4203 identical=0
short cases=33 hit=33 success=31 later=519 refs_bad=0 split=2
seek cases=7 hit=7 success=0 later=73 refs_bad=0 split=7
改后
full cases=33 hit=33 success=0 later=0 refs_bad=0 split=0
short cases=33 hit=33 success=0 later=0 refs_bad=0 split=0
seek cases=7 hit=7 success=0 later=0 refs_bad=0 split=0
decode sequential=0 pixels=2143 hr=00000000 bad=0
sequential hr=00000000 writes=34 refs=1 nested=34 split=0
decode sequential=1 pixels=2553 hr=00000000 bad=0
~~~

[0740](../../base/wine-patches/0740-wic-gif-stream.patch) 只碰 windowscodecs 的 gifformat.c。按 GIF89a 第 15～23、27 节，
从屏幕描述符、色表、控制块、图像描述符到 LZW 码长、满块、末块、零长度结束块和尾标统一核数。写入报错保留原错误，短写沿用回填的 STG_E_WRITEFAULT。
输出失败后流里可能已有半帧，不能保证回滚，记录首次错误，阻止后续提交和建帧。尺寸越界在输出前检查。取还流引用和写入、定位都在锁外。
调用者仍需丢弃残缺文件，换新流和编码器重存。未实现文件级原子替换。

固定画布三帧都为 37×23，禁止定位也能读回全部色号。加 `--reenter` 时从每次写入回调里再提交编码器，34 次均未提前封尾。
另测不重试、不重入也通过。没测并发或真实磁盘写满，精确错误码和真机是否允许重试见[补问](questions-for-windows.md#self-b-031b234)。

## 复测

本地 Wine 用 make -j3 先后重编旧版和新版，换进 rt。单取涉及 gifformat.c 的 0154、0155、0191、0573、0645、0740，
用 patch -F 0 逆序撤回再按序重打，0645 和 0740 后各与对应源码 cmp 一致。重编重打版两种位数的 --trace 输出和首次修后逐字一致。
wicleft 常规和 screen 均 errors=0。JPEG XR 各 313 次、JPEG 各 22 次故障无误报。按 wic.py 计分，第一卷 64、32 位各 349、350，
第二卷各 303/362，退出 1，常规矩阵与真机同为 `tested=159 bad=14 skipped=4`。另跑 all 各 `tested=6410 bad=14 skipped=0`，退出 1，改前后 cmp 相同。

沙盒拒绝跨进程放句柄，以上只验同进程。未跑全套补丁和整套大图、变异题。沙盒外在有夜跑工具和 rt 的干净工作目录留足空间，重打后跑下列命令。
~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" SMALL_JOBS=1
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/gif.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export TMPDIR="$work" KEAINIE_HOME="$work/home"
    mkdir "$KEAINIE_HOME"
    bash night-tools/dll.sh windowscodecs
    (cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
    b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
    cp "$b/keainie-base" "$work/"
    for f in libbase_host.dylib ntdll.so win32u.so winemac.so fixture.so webview.so; do
        cp "$(find "$b/build/base-host" -name "$f" -exec ls -t {} + | head -1)" "$work/"
    done
    bash tools/nt-answers/wicleft.sh "$KEAINIE_BASE_RT" "$work/keainie-base"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" wic.c wic2.c
)
~~~
