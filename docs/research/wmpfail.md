# JPEG XR 写到一半报错（B198）

## 能丢多少

据微软 [ISequentialStream::Write](https://learn.microsoft.com/windows/win32/api/objidl/nf-objidl-isequentialstream-write)
和 [IStream::Seek](https://learn.microsoft.com/windows/win32/api/objidl/nf-objidl-istream-seek)，写入要看实际字节数，定位也可能失败。
[帧提交](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapframeencode-commit)
和[编码器提交](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapencoder-commit)都报告成功，调用方就会以为图片存好了。
[第三轮](wicleft.md)的正常往返没遇到写流错误。

[新题](../../tools/nt-answers/wmpfail.c)用 17×19 的 24 位 BGR 图。以正常保存时的调用次数为准，每次新建一条内存流和一个编码器，
只让第 i 次非空写入或定位失败一次。磁盘满返回 STG_E_MEDIUMFULL，短写让内存流少收一个字节仍答成功，定位失败返回 STG_E_SEEKERROR。
短写是特意构造的异常。若两次提交都成功，和正常流逐字节对照。64 位和 32 位改前相同。

```text
writes=133 seeks=47 hr=00000000
full at=121 bytes=134 expected=2140 identical=0
full cases=133 hit=133 success=1 later=12 refs_bad=0
short at=121 bytes=2139 expected=2140 identical=0
short cases=133 hit=133 success=1 later=12 refs_bad=0
seek at=42 bytes=2140 expected=2140 identical=1
seek cases=47 hit=47 success=1 later=13 refs_bad=0
```

第 121 次写入丢掉了 2006 字节或 1 字节，之后还写了 12 次。第 42 次定位失败后仍写了 13 次，这一份与正常文件相同。
这三次都是 `frame=00000000 encoder=00000000`。另外 310 次都报错。未复现输出流引用泄漏。

## 改在哪里

[0582](../../base/wine-patches/0582-wic-wmp-stream.patch) 只改 Wine 的 wmphoto 包装层。原来回调已经检查了返回值和数量，
但只要编码库最后答成功，帧就会被标成完成。现在把本次写入分成空闲、正在写、已出错三种状态。
一旦出错，余下回调不再访问调用者的流。释放编码库对象后再核对状态，沿用原有报错路径。解码端不累积错误。
调用者的流可能已有部分字节，补丁不撤销已写内容，也没改重试规则。

用 night-tools/dll.sh 重编两种位数。另在原文件上用 patch -F 0 只打 0582，与整套生成的文件 cmp 一致。
新题两种位数用 -Wall -Werror 编过。加上两次提交有无一成一败的检查后，--trace 两份输出 cmp 相同，摘要如下。

```text
writes=133 seeks=47 hr=00000000
normal cases=1 hit=0 success=1 later=0 refs_bad=0 split=0
full cases=133 hit=133 success=0 later=0 refs_bad=0 split=0
short cases=133 hit=133 success=0 later=0 refs_bad=0 split=0
seek cases=47 hit=47 success=0 later=0 refs_bad=0 split=0
```

各 313 次都答 `frame=80004005 encoder=88982f04 later=0 refs=1`。later 只数报错后的非空写入。
释放帧和编码器后，流都只剩题目持有的一份引用。没量库内的分配。具体报错阶段和错误码等[真机答卷](questions-for-windows.md#self-b-006b198)。

## 复测

- [wicleft.sh](../../tools/nt-answers/wicleft.sh) 加了这道题。灰、BGR、RGB 三张 JPEG XR 往返均为 bad=0。
  两种位数各跑了 6536 次变异，含 JPEG XR 头八字节，坏图有 Unrecognized WMPTag 提示。129 MiB PNG、JPEG 各读五个矩形，均 errors=0。
- 两卷按 wic.py --score 去掉新位图的 first。第一卷 64 位 349、32 位 350（含 END），第二卷各 303/362。
  第二卷进程退出 1，`Wic2/matrix tested=159 bad=14 skipped=4` 和[64 位](../../tools/nt-answers/wic2/windows-2025.tsv)、[32 位](../../tools/nt-answers/wic2/windows-2025-32.tsv)的答案相同。
- 沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只验了进程内内存流。未用真实磁盘满或跨进程流。

带 rt 和夜跑工具的仓库根目录可复测。命令会重编并替换两份 wmphoto.dll，wicleft.sh 自建测试家并清掉，输出留在 target-cx。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
    mkdir -p "$CARGO_TARGET_DIR"
    KEAINIE_HOME="$(mktemp -d "$CARGO_TARGET_DIR/wmp.XXXXXX")"
    trap 'rm -rf "${KEAINIE_HOME:?}"' EXIT
    export KEAINIE_HOME TMPDIR="$KEAINIE_HOME"
    bash night-tools/dll.sh wmphoto
    (cd base && cargo build --offline -j 3 --target x86_64-apple-darwin -p base-host)
    b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
    so=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
    test -n "$so"
    cp "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$KEAINIE_HOME/"
    bash tools/nt-answers/wicleft.sh rt "$KEAINIE_HOME/keainie-base"
)
~~~
