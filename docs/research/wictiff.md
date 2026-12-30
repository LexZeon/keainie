# WIC 和 GDI+ 保存 TIFF（B235）

微软 [ISequentialStream::Write](https://learn.microsoft.com/windows/win32/api/objidl/nf-objidl-isequentialstream-write)、
[Read](https://learn.microsoft.com/windows/win32/api/objidl/nf-objidl-isequentialstream-read) 和
[IStream::Seek](https://learn.microsoft.com/windows/win32/api/objidl/nf-objidl-istream-seek) 分别给出传输量和定位结果。
TIFF 6.0 的下一页目录偏移记在前一页的目录尾。保存多页图时还要读已有目录、回填偏移。
[提交一帧](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapframeencode-commit)之后，
[提交文件](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapencoder-commit)仍可能失败。

## 从 18462 字节到 8 字节

[内存流题](../../tools/nt-answers/wmpfail.c)用 97×63 的 24 位 BGR 图。--single 走 WIC，--plus 用
[真机答卷](../../tools/nt-answers/wic/windows-2025.tsv) 的 plus_encoder_TIFF 走 GDI+。--tiff 走 WIC 写三页，
每页减一列，改变颜色和作者，另写 Exif 拍摄时间。每页分两次交扫描线，正常保存后倒序读回每页尺寸、每个像素及所写的两项属性。
用正常保存的调用次序，每次换新流，只让一个位置出错。满时报 STG_E_MEDIUMFULL，短写少收一字节仍答成功，
另测定位失败、目录读取报错、目录少读一字节。只比较答成功的输出，残片不送去解码。

两种位数的 --trace 各组改前、改后分别 cmp 相同。下表每格为每种位数的次数。旧版答成功的 85 次中，58 次文件不同，
另 27 次输出碰巧逐字节相同，不能说都丢了数据。

| 入口 | 故障数 | 旧版答成功（满、短写、定位、读错、短读） | 其中内容不同 | 0741 答成功 |
| --- | ---: | --- | ---: | ---: |
| WIC 单页 | 17 | 4、4、7、0、0 | 12 | 0 |
| WIC 三页 | 103 | 5、5、23、8、8 | 28 | 0 |
| GDI+ 单页 | 23 | 6、6、9、0、0 | 18 | 0 |

改前分别截取三组的原始输出。单页第二次写满时只剩文件头，多页第十八次写满时缺末页。
即使长度没变，目录回填也可能不对。

~~~text
full at=2 bytes=8 expected=18462 identical=0
full at=18 bytes=36912 expected=55023 identical=0
full at=22 bytes=55023 expected=55023 identical=0
plus mode=1 at=2 status=0 later=0
full at=2 bytes=8 expected=18514 identical=0
~~~

## 提交和释放分开

[0741](../../base/wine-patches/0741-wic-tiff-stream.patch) 只改 windowscodecs 的 libtiff.c。
据 libtiff 的 [TIFFFlush](https://libtiff.gitlab.io/libtiff/functions/TIFFFlush.html) 和
[TIFFClose](https://libtiff.gitlab.io/libtiff/functions/TIFFClose.html)，关闭没有写入结果可查。
显式提交时先刷出最后一页，再用 TIFFSetMode 改成只读后关闭，防止释放时再刷一次。旧版把关闭当作提交，固定答成功。
只检查刷出结果也不够，有些定位失败后库会继续写。在编码器自己的回调上下文里记住最先的错误，
随后不再访问输出流。读、写核数，短读短写分别按 STG_E_READFAULT、STG_E_WRITEFAULT 传回。
读图仍允许探测末尾的短读。沿用外层编码器的锁外调用。重试不会重新写半个目录，调用者应另换流和编码器，残片不自动回滚。

据 [IUnknown::Release](https://learn.microsoft.com/windows/win32/api/unknwn/nf-unknwn-iunknown-release)，最后一份引用归还后不能再访问流。
abandon 提交所有帧但不提交文件，先放掉调用者自己的流引用，最后释放编码器。题中流对象留在栈上供计数，
不真的销毁。旧版先归还流再关 TIFF，单页、三页分别在引用归零后读写或定位 9、23 次，修后都是 0。

改后 --tiff --retry --reenter 摘录。每次写回调里尝试提交，正常三页 22 次均未提前成功，单页 5 次也相同。
later 只数故障后的非空写入。split 记提前提交或出错后重试写行、提交成功的用例。

~~~text
decode pages=3 pixels=18144 nested=22 hr=00000000 bad=0
reads=10 size=55023 writes=22 seeks=39 hr=00000000
tiff mode=1 at=18 frames=3 hr=00000000 encoder=80030070 later=0
full cases=22 hit=22 success=0 later=0 refs_bad=0 split=0
short cases=22 hit=22 success=0 later=0 refs_bad=0 split=0
seek cases=39 hit=39 success=0 later=0 refs_bad=0 split=0
read cases=10 hit=10 success=0 later=0 refs_bad=0 split=0
shortread cases=10 hit=10 success=0 later=0 refs_bad=0 split=0
abandon hr=00000000 refs=0 stale=0
~~~

## 复测范围

在夜跑树抽出涉及 libtiff.c 的 0154、0190、0573、0741，patch -F 0 逆序撤回再顺序重打。
0573 后和旧源码相同，0741 后和新源码相同。用 make -j3 重编 windowscodecs 两种位数，换入 rt。
普通运行和加重试重入都验过。两种位数的 WIC 和 GDI+ 单页各读回 6111 点。另跑 wicleft 常规及 screen 均 errors=0，
JPEG XR、JPEG、GIF 的 313、22、73 个故障点通过。wicfuzz 六种格式各 1000 次，均有 tiff done=1000 frames=186 items=629。
第一卷各对 349、350 行，第二卷各 303/362，退出 1，矩阵与真机同为 tested=159 bad=14 skipped=4。旧题 wic.c 编译仍有缩进警告。

沙盒拒绝跨进程放句柄，只验同进程。未测实际磁盘写满、并发或真 Windows 的错误码及能否重试，见[补问](questions-for-windows.md#self-b-033b235)。
沙盒外用留足空间的干净夜跑树，重打全套补丁并跑含大图的整套脚本。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" SMALL_JOBS=1
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/tiff.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export TMPDIR="$work" KEAINIE_HOME="$work/home"
    mkdir "$KEAINIE_HOME"
    bash night-tools/dll.sh windowscodecs
    (cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
    b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
    cp "$b/keainie-base" "$b/libbase_host.dylib" "$work/"
    for f in ntdll.so win32u.so winemac.so fixture.so webview.so; do
        cp "$(find "$b/build/base-host" -name "$f" -exec ls -t {} + | head -1)" "$work/"
    done
    bash tools/nt-answers/wicleft.sh "$KEAINIE_BASE_RT" "$work/keainie-base"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" wic.c wic2.c
)
~~~
