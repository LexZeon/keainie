# WIC 分批取图保存（B154）

据微软 [WriteSource](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapframeencode-writesource)，
调用者可以给整张位图，也可以给来源里的矩形。[CopyPixels](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapsource-copypixels)
能按矩形取像素，[WritePixels](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapframeencode-writepixels)
可分次追加整行。原来的共用路径在两者之间分配整块选区，行宽乘位深、行距乘高度都用 32 位算。
保存一张 4096×3072 的 24 位图，来源一次就得填满 36 MiB。若来源拿不出这么多临时空间，这次保存就失败。

## 先验整块，再逐批取

[0749](../../base/wine-patches/0749-wic-write-source.patch) 改通用编码器、BMP、GIF 和共用取图函数。

- 三处都传入帧里还空着的行数。先核对整块宽度、行数、来源边界和有符号坐标范围，避免写到最后才发现末行放不下。
  通用编码器在锁里取尺寸等设置，锁外问来源。自动设置好尺寸、格式和分辨率后再取一次状态。
- 用 64 位算每行字节数，1 和 4 位图在行末向上补到整字节。沿用 0573 的 128 MiB 单行限制。
  暂存区通常至多 1 MiB，一行超过它时只取一行。这是底座的空间选择。每次只改来源矩形的纵坐标和高度，复用转换器、色表和缓冲。
- 来源或编码器报错就停止。已经交给编码器的行不回滚。若在一块中途失败，调用者不知道已经写了几行，重新保存应从新帧和新流开始。
  BMP、GIF 和隔行 PNG 编码器自己仍可能存整图，转换器也可能另要空间。下表量的是图源收到的最大缓冲长度，不能据此推算整个进程的峰值。
- 据[帧提交](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapframeencode-commit)
  和[文件提交](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapencoder-commit)，所有帧要先提交。
  旧 GIF 只看输出流有没有出错。若失败发生在取图阶段，它仍能写结束符，文件缺帧也答成功。
  现在建帧成功才计入未提交数，写完该帧才减一。没有写出文件头或还欠帧时不写结束符，允许把缺的行补齐后再交。

## 同一底座，两种位数

[题](../../tools/nt-answers/wicsource.c) 按坐标生成像素，对照组按最多 64 KiB 或一行分批直写。
同一容器、同一选区保存到两个独立内存流，从头比到末字节。含 PNG、BMP、GIF、TIFF、JPEG，
1、4、8 位索引，24 位 BGR 和 RGB 转 BGR。2026-12-29 在夜跑树 5ec311d4e 上串行测，x86_64、i686 各得下表结果。

| 项目 | 改前 | 改后 |
| --- | ---: | ---: |
| 4096×3072 PNG，取图次数 | 1 | 37 |
| 上图最大一次，字节 | 37748736 | 1044480 |
| 349527×3 BMP，最大一次，字节 | 3145743 | 1048581 |
| 来源限量，成功且文件相同 | 1/10 | 10/10 |
| 全部有对照文件的组合，逐字节相同 | 34/43 | 43/43 |
| 先交七行再多送一行，拒绝后重送正确 | 8/8 | 8/8 |
| 第二次取图出错，命中且两层提交都失败 | 1/8 | 8/8 |

原来只有 RGB 转换器自己分批，另外七组没有第二次取图。改后八组均为 errors=1 later=0 refs=1。
另在第二帧试 GIF。第一帧已提交，第二帧先送七行，再让下次取图报错。旧版提前封尾，补送后无法完成，改后可以恢复。
默认汇总的 cases 只数 51 组，bad 还包括 GIF 双帧和开启的附加检查。它按本地取图上限计数，超过上限也算一项。

~~~text
改前
gif pages read=8003001e frame=88982f04 early=00000000 retry=88982f04 refs=1
cases=51 equal=34 limited=1 stopped=1 recovered=8 bad=47
改后 --check
gif pages read=8003001e frame=88982f04 early=88982f04 retry=00000000 refs=1
tall calls=2 peak=1044480 write=8003001e frame=88982f04 file=88982f04 refs=1
outside hr=80070057 retry=00000000 calls=3 refs=1
cases=51 equal=43 limited=10 stopped=8 recovered=8 bad=0
~~~

tall 的逻辑图为 4096×349526×3 字节，超过 4 GiB。只生成第一批，第二批立即报错。没有完整保存这么大的文件。
outside 多取一行，未调用来源取像素。改正后分三批保存。两种位数的 --check 输出逐字相同。
未验实际内存耗尽、同一帧并发修改、主动放弃已建的 GIF 帧后能否保存前面的帧。批量、失败返回和重试行为等[真机题](questions-for-windows.md#self-b-041b154)。

## 回归和复测

在工作树内对四个文件反打、正打所涉九份补丁，patch -F 0 后逐字一致。make -j3 编 windowscodecs 和共用源码的 wmphoto，换入 rt。
同一新家串行跑两种位数。BMP 各 756 组，JPEG 各 43 项，原 GIF 写流 73 个故障点、JPEG XR、单页多页 TIFF、
GDI+、wicleft 的 screen 和 fuzz、wicfuzz 六种各千次都过。按 small.txt 对应答卷用 wic.py 计分，
第一卷 349、350，第二卷各 303，退出 1。矩阵行和真机同为 tested=159 bad=14 skipped=4。沙盒拒绝跨进程放句柄，只测同进程。

在有空间的干净夜跑树根执行下段，重打全套、另跑大图和独立家两卷。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 SMALL_JOBS=1
    mkdir -p "$CARGO_TARGET_DIR"
    test "$(du -sm "$CARGO_TARGET_DIR" | cut -f1)" -lt 1200
    bash night-tools/dll.sh windowscodecs wmphoto
    bash tools/nt-answers/wicleft.sh rt
    bash night-tools/small.sh wic.c wic2.c
)
~~~
