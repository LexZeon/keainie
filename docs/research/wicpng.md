# WIC 保存 PNG，写到一半再试（B154）

据微软 [ISequentialStream::Write](https://learn.microsoft.com/windows/win32/api/objidl/nf-objidl-isequentialstream-write)，
写入时要核对实收字节数。按 [PNG 规范](https://www.w3.org/TR/PNG/)第 5 章，每一块依次有长度、类型、数据和校验值。
若流已收下半个块，直接在后面再发一次块头会破坏文件。
[WritePixels](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapframeencode-writepixels)
分次追加扫描线，[帧提交](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapframeencode-commit)
完成这一帧，[文件提交](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapencoder-commit)完成文件。

## 出错在哪一步

旧版能发现写满或短写，第一次已经报告失败。但调用者重试时，写文件头、写行和封尾都还会使用上一次失败的写状态。
以 4 位隔行图为例，最后一次写入少一个字节，重试提交后又向流写了 149 次，两层提交都成功。
[题](../../tools/nt-answers/wmpfail.c)的 --png --indexed --adam7 --retry --reenter --trace 摘录如下。

~~~text
改前
png mode=2 at=48 part=3 first=80004005 again=00000000 frame=00000000 file=00000000 later=149
short at=48 bytes=426071 expected=53464 identical=0
改后
png mode=2 at=48 part=3 first=80004005 again=80004005 frame=80004005 file=88982f04 later=0
short cases=48 hit=48 success=0 later=0 refs_bad=0 split=0
~~~

[0750](../../base/wine-patches/0750-wic-png-stream.patch) 在 libpng 报致命错误后销毁写状态、释放隔行图暂存。
后续建帧、写行和提交都会检查状态。沿用原有错误出口和通用编码器锁外写流的做法。不会回滚已经交出去的字节。
重新保存要换新编码器和干净的输出流。在进入编码库前发现输入字节数不够，仍能在原帧改正重送。

原来顺序图按本批行数、隔行图按整图高度分配行指针表，出错跳回后还要用跳转点之后赋值的局部指针释放表。
现在共用固定的 64 个行指针，逐批写。隔行仍保留整图像素，按 Adam7 次序交七遍，成功封尾后也立即放掉像素。
没有放宽原来的 128 MiB 隔行缓存限制。

## 验证

在夜跑树 90e17361e，改前改后都用 make -j3 编 windowscodecs，换进 rt。x86_64、i686 顺次跑，以下每项是单个位数的结果。
两边带 --trace 的输出逐字相同。每张图有 117 行，先交 77 行再交 40 行，行距 458，末行只给 453 字节。
24 位图宽 151，4 位图宽 905，最后半字节不比。正常文件解码后逐行对像素，索引图还比 16 个含透明度的颜色。

用正常写入次数定题数。每次只在一个位置报 STG_E_MEDIUMFULL 或实收少一字节仍答成功。第一次报错后重试同一步，
再看能否完成文件。只对报告成功的文件逐块查长度、CRC 和结束位置，故障文件不交解码器。

| 格式 | 故障点 | 旧版重试后成功 | 其中与对照不同 | 其中块检查失败 | 旧版出错后追加写入次数 | 改后成功 / 追加写入 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| BGR 顺序 | 54 | 12 | 10 | 10 | 332 | 0 / 0 |
| BGR 隔行 | 54 | 12 | 11 | 10 | 920 | 0 / 0 |
| 索引顺序 | 96 | 54 | 51 | 50 | 2348 | 0 / 0 |
| 索引隔行 | 96 | 54 | 52 | 50 | 2936 | 0 / 0 |
| 合计 | 300 | 132 | 124 | 120 | 6536 | 0 / 0 |

旧版有八份恰好相同，还有四份不同但通过了块检查，未判断这四份能否解压。未重试的另 300 个故障点，改前改后均无成功。
正常组回调中尝试提前提交，四图共 150 次，无一次提前成功。两批输入分别少报一个字节，各答 80070057、writes=0，改正后全图正确。
用 [WIC 限长子流](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicstream-initializefromistreamregion)
另测 16 组。长度正好时四份与正常输出逐字节一致，少一字节、少两字节、只给一半时都失败，前后哨兵不变。

## 回归与复测

libpng.c 涉及九份补丁，反打、正打均用 patch -F 0，回放后逐字一致。双位数各跑 wicsource 51 组、BMP 756 组、
JPEG 43 项、wmpfail 其余格式、wicleft 的 screen 和 fuzz、wicfuzz 六种各千次，均通过。
按 small.txt 对应答卷用 wic.py 计分，wic 各 349、350，wic2 各 303，第二卷仍退出 1。
沙盒拒绝跨进程放句柄，只测同进程。没有真磁盘写满、实际分配失败或 Windows 重试答卷，详见[真机题](questions-for-windows.md#self-b-042b154)。

在有空间的干净夜跑树根执行下段，重打全套并复测大图和独立家两卷。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 SMALL_JOBS=1
    mkdir -p "$CARGO_TARGET_DIR"
    test "$(du -sm "$CARGO_TARGET_DIR" | cut -f1)" -lt 1200
    bash night-tools/dll.sh windowscodecs
    bash night-tools/small.sh wic.c wic2.c
    bash tools/nt-answers/wicleft.sh rt "$CARGO_TARGET_DIR/bin/keainie-base"
)
~~~
