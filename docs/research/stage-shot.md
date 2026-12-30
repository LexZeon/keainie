# 台子跨进程截图（B170，2026-12-27）

[childview.c](../../tools/nt-answers/childview.c) 问过交换链、遮住一角、移动、形状和嵌套。
[xdraw.c](../../tools/nt-answers/chromium/xdraw.c) 的 GDI 画到别人窗口时，画布在窗口主人那里。
[合成器记录](composition.md) 和微软 CreateTargetForHwnd 说明上下层相对子窗口摆。
因此台子先看整个桌面的窗口牌，再按 HWND 找画面。没有窗口的绘制进程也要问。

- 开着台子才启动收图线程。每个进程登记层名，文件锁随进程退出释放。带头的只写一张 BMP，文件名里的 `%p` 用带头进程的 Windows 进程号。取消以前按子进程另存副本的做法。
- 每次新建目录，所有进程一起答。GDI 画布只取一次。OpenGL 读 SwapBuffers 留下的前缓冲。
  DXMT、Vulkan 和合成器走离屏 CAMetalLayer，台子用苹果 MTLDrawable 的 addPresentedHandler: 接纹理，收到请求才拷像素。
  带头的按子树从下往上画，裁到父客户区和形状，按整个客户区缩放。上层在子树之后画，整窗透明度最后乘一次。
- 只等 285 毫秒，留 15 毫秒给调度。到期改目录名，迟到的和上一轮的都不能进入本轮。这个上限只管等回答，读文件、拼图和写 BMP 另计。
  缺图涂紫黑格，`out` 写 `missing <Mac 进程号> <十六进制 HWND> <层> <左> <上> <右> <下>`，坐标是屏幕像素。层 0 是窗口或 GDI，1 是交换链，2、3 是合成器下、上层。
  进程在第一次登记层名之前就不答且没有自己的窗口，只有 `missing <Mac 进程号> unknown`，不能确定矩形。
- 普通 GDI 子窗口已画进同一张画布，不能复原被覆盖的底色。单独交来的分层画面、交换链和合成器层保留各自的透明度。
  没改跨进程建子窗口、设父窗口的支持范围。两个进程同时往同一 HWND 的同一种交换链交图时标缺图，先后规则还要问真 Windows。

## 验收

在这份工作目录的根下运行。脚本用本地 cx-things/rt、MinGW 和 Rust，另建 KEAINIE_HOME，始终不开窗口。
父进程开红底窗口、子窗口和盖住右下角的蓝色兄弟窗口。另一个底座进程只拿子窗口句柄，创建 D3D11 交换链，清成绿色后 Present。
脚本检查两个进程号、192 DPI、图像大小和五个采样点，失败返回非零。第一行是存放 BMP 和日志的目录。

```sh
python3 -I base/tests/stage-shot.py gpu
```

本机运行了 `local`（一进程 GDI）和 `software`（底座画 GDI，Python 进程交半分辨率绿图，下一次不答）。
沙盒没有实测显卡呈现、跨进程 GetDC 和实际浏览器。以下是软件帧和第二次截图的输出摘录。

```text
view 10022 238592 192
2400 1600 ff0000 00ff00 00ff00 0000ff 0000ff
missing 58036 10022 1 140 140 340 180
missing 58036 10022 1 140 180 260 260
```

基线首次等窗口 12 秒超时，没取得改前图片。后续探针给冷启动留了 40 秒。沙盒拒绝调优先级、跨进程放句柄，原命令自行继续，没提权。图形库还报告缓存路径失败。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
info:  Failed to set Metal cache path, fallback to system default
```

在 base 工作区跑了 fmt、x86_64-apple-darwin 的 base-host 库 Clippy（-D warnings）和选测。没有跑全仓库脚本，里面有工作目录外的运行时检查和真窗口测试。首次三个进程不答时量到 301.571458 毫秒，缩短轮询期限后重测如下。时间包括建请求、收口和读结果，不含拼图和写 BMP。

```text
    Finished `dev` profile [unoptimized] target(s) in 18.40s
三处不答，共等 287.67675ms
test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 764 filtered out; finished in 0.29s
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 769 filtered out; finished in 0.00s
```

还想问真 Windows 两件事。

1. 两个进程各给同一个子 HWND 建普通交换链，第二条能否创建？如果能，交替 Present 红、绿，再拆掉最后交的那条，屏幕 BitBlt 分别读到什么？
2. 半透明的 WS_EX_LAYERED 子窗口用 GDI 画，下一层是别的进程的交换链。上层重画、下层换帧、挪开上层以后，重叠点分别读到什么？请同时记录两扇窗口的 WS_CLIPSIBLINGS 和父窗口的 WS_CLIPCHILDREN。
