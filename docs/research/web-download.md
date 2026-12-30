# WebView2 下载收尾（B175，2026-12-28）

> 以下实测和输出来自 `e49210e3`。合入当前树后重跑的范围见第 1 批夜报。

依据 [WKDownloadDelegate](https://developer.apple.com/documentation/webkit/wkdownloaddelegate)、
[WKDownload](https://developer.apple.com/documentation/webkit/wkdownload) 的取消完成块、macOS 的 openat(2)、fstat(2)、unlinkat(2)、fcntl(2)
和 [ADR 0366](../adr/0366-webview2-decisions.md)。这次只改 [Mac 委托](../../base/crates/host/src/cocoa/webview.m)。
应用选的 Windows 路径仍交给 DLL 处理。没有改 WebView2 的接口、状态值或传输格式。

## 两份同名文件

在[委托替身](../../base/tests/webview-state.m)里模拟 WebKit 写入三个字节 `61 00 62`，把临时目录改名，
再在原位置建同名目录和内容为 `keep` 的文件。原实现按旧路径读回和删除。成功通知带回了另一份内容，失败通知也会删掉另一份文件，两种情况下原稿都留在改名后的目录里。
另让替身在 cancel 调用返回前送达完成通知，原实现把 `part` 四字节当作成功下载排队。这是人为固定的次序，未在真实 WebKit 观察到该时序。

改前运行旧题通过。加题后第一次运行有九条断言失败，包含对取消完成块的检查。节选如下。

    失败 291 expected ? [body isEqual:expected] : !body.length
    失败 309 [[NSData dataWithContentsOfURL:file] isEqual:other]
    失败 310 ![fm fileExistsAtPath:moved.path]
    失败 283 last && last->op==DownloadEnd && last->tag==s.serial && last->value==(expected!=nil)

现在把 0700 临时目录打开后才交出路径。按目录句柄打开 data，按同一个文件句柄查长度和读取，只接普通文件。
读不全、读完长度变了、超过 32 MiB 都不给成功。清理时只删原目录里的 data，再用 F_GETPATH 找目录现名，
核对设备号和文件号后只删空目录。取消时先从活动表撤下任务，归还预留的完成位置。WebKit 取消完成块只留目录，晚到的委托消息不再认领任务。

## 离线复测

在仓库根运行。每次只跑一种架构。程序使用指定的临时目录，不建网页、不发请求。两种架构输出相同。

```sh
set -eu
mkdir -p target-cx
d=$(mktemp -d "$PWD/target-cx/web-download.XXXXXX")
trap 'rm -rf "${d:?}"' EXIT
export KEAINIE_HOME="$d" TMPDIR="$d" CLANG_MODULE_CACHE_PATH="$d/modules"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_TRASH_TEST="$d/trash"
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
for arch in x86_64 arm64; do
    target=$arch
    if test "$arch" = arm64; then target=aarch64; fi
    clang -target "$target-apple-darwin" -mmacosx-version-min=15.0 -fobjc-arc -fblocks -Wall -Werror \
        -framework WebKit -framework AppKit -framework Foundation base/tests/webview-state.m -o "$d/state-$arch"
    "$d/state-$arch"
    (cd base && cargo test --offline --locked -j 3 -p base-host --target "$target-apple-darwin" --lib system_component_by_basename -- --test-threads=1)
done
python3 -I base/tests/webview-order.py
node base/tests/webview-js.mjs
```

    下载换目录、取消重入、关闭、迟到通知、空文件、满队列和 32 MiB 边界通过
    test calls::tests::system_component_by_basename ... ok
    原表 108，已接 35，本轮第一档 24，第二档 31，第三档 18

新增九种情况。成功和失败各换一次目录，分别从取消、关闭退出，再测旧任务还在收尾时开下一份。
末四题都不预报长度。空文件成功，队列只剩完成位置时一字节也不交，32 MiB 逐块拼回核对，超出一字节整份失败。
核对剩余文件、队列内容、结束标记和预留计数。装库题只核 DLL 名字，接口分档只比仓库自己的表。

## 还要验

- 建整份 C 盘要查工作区外字体。获准后在带 rt 的仓库根跑 `python3 -I base/tests/webview.py --fixture-only`，复核两种位数 DLL 的写文件和回调。这个模式不调用真实下载委托。
- 另用测试页和动态加载器实测下载。分别在开始写后取消、关闭控件、再下同名文件，核对 Windows 目标原件、临时目录、完成通知次数和实际字节。SDK 和真页复测见[上轮](webmore.md)。
- 没有验证进程突然退出、取消完成块不回来、目录内的 data 自身被替换或等长改写。核对目录和删空目录是两次调用，仍有并发间隙。断电或清理失败可能留下临时文件。
