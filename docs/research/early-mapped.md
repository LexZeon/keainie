# 选址或移开时记住旧稿正文（B174、B141⑭）

微软 DOC_INFO_1、EndDocPrinter 和 [ADR 0334](../adr/0334-base-print.md) 把指定输出位置与交付成品分开。[Server 2025 的两人存盘](../../tools/nt-answers/two-files/save.windows-2025.txt)有 `SV/writing_7_MoveFileEx 5 wrote=1 doc=later new=new`。底座要保护仍能写的旧稿。
[目录改名第 65 类标志 3](../../tools/nt-answers/rename/windows-2025.tsv) 的 `Rename/folder_over_file_3` 答 c0000103，照旧拒绝。这次只管[原有的普通目录覆盖](aside-writes.md)和打印到文件。下面是 Mac 侧的保稿办法，真机卷没有规定如何处理 Mac 上的映射写，也不据此推断新的 Windows 状态码。

## 两段原来看不见的改写

Apple mmap(2)、pread(2)、kqueue(2)。在本地卷用 MAP_SHARED 改一个字节，尚未 msync 时，原描述符能读到新值，写入通知和时间却可能都没变。[上一轮](cover-mapped.md)从打印准备查共享时起比对。若作业早已开始，此时读到的可能就是改稿。目录覆盖会先移开普通文件，此前只听事件、比时间和长度。

- 按 Apple openat(2)、fstat(2)、fstatfs(2)，[选址](../../base/crates/host/src/files/output.rs)在作业入表前，从选好的目录打开原件，沿途不跟符号链接。只为本地、非云端占位、可读的普通文件留下 1～65536 字节正文。读完就关，每个作业各自保留，撤销或关闭时随作业释放。访达拖出只接空名，已占用的目标不读。
- [交付](../../base/crates/host/src/files/moves/writes.rs)仍查原目录、文件号、属性、待删和共享。用选址时的正文与正要覆盖的原件逐字节比，读不全或不同都拒绝，清掉自己的临时稿。固定文件号盘上交付成功又失去旧稿最后一个名字，仍用同一份正文作事后核对，沿用原来的克隆和抄写补救。
- Apple renameatx_np(2)、unlinkat(2)。[目录移开旧稿](../../base/crates/host/src/files/moves.rs)前先听写入再读正文。原描述符留到收尾，删临时名以前再比。变过就按原有恢复办法放回，正名已是目录就找空闲编号。没有复制正文到另一份文件，能按原文件号找回。大文件和占位文件沿用 O_EVTONLY。读权限不足仍尝试原有监听，申请不到监听就停。
- 已能打开本地小稿，但读取出错时，在选址或移开前停下。普通文件改名、硬链接覆盖取不到正文时的处理不变。拖入稿的交付校验与打印共用读取入口，凭据格式不动。

## 复现

起点 3a5357b03。Apple 芯片 Mac，未优化，无头、单显示器、虚拟打印，临时目录在工作树内。[映射题](../../base/crates/host/src/files/moves/draft/mapped/early.rs)在同一线程的指定时点改一个字节，查完正文和名字才撤映射。长度和偏移分别为 1/0、8193/4096、16385/16384、65536/65535。下表为出错组数，不能据此估计日常概率。

| 改写时点 | 组数 | aarch64 修前 | aarch64 修后 | x86_64 修后 |
|---|---:|---:|---:|---:|
| 虚拟 RAW 开始后、写数据前 | 8 | 8 | 0 | 0 |
| 文件输出写入临时稿后、交付前 | 8 | 8 | 0 | 0 |
| 目录覆盖，藏起后、拿走后、动手前、动完手各一批 | 32 | 32 | 0 | 0 |

打印分别经正名和另一个硬链接写旧稿。修前原描述符能读到 9，正名已变为 private。8 组还可经另名找回，另 8 组丢了最后一个名字。修后检查原件、目录项数和临时稿，再选同一路径交付成功。另验两个作业先后选同一文件，中间有改写，先选的遭拒，后选的成功。
目录分别在同目录、跨目录改名，要求新目录及内容在正名，原句柄记名正确，二号不动，三号仍是改过的原件。

~~~text
开始作业后 1 字节 另名=false 交付=true 原句柄=9 正名首字节=112
打印开始后、写临时稿时各 8 组，错 [8, 8]
目录覆盖四个时点各 8 组，错 [8, 8, 8, 8]
打印开始后、写临时稿时各 8 组，错 [0, 0]
目录覆盖四个时点各 8 组，错 [0, 0, 0, 0]
~~~

[读失败题](../../base/crates/host/src/files/moves/aside_writes/unwatched.rs)只在本线程读取正文前预排一次 EIO。0 和 65537 字节不读，1 和 65536 字节停下。目录原件和源目录都在，撤去错误后用原句柄再改成功。拖出遇到已占用的名字，错误仍留在预排处。另过原有 0200、0400、0600 打印权限题。

## 无冲突时的开销

aarch64 调试版，同一临时目录，修前修后轮换先后六对。每轮取七批的中位，每批 30 次。每次都准备 65536 字节旧稿。目录从调用改名到返回，打印从虚拟选址到结束和关句柄。准备和复位不计。下表是每次纳秒。

| 入口 | 六轮改前 | 六轮改后 |
|---|---|---|
| 目录覆盖 | 341276、341836、344526、397837、382847、354651 | 358233、374051、365188、362311、362643、366276 |
| 虚拟打印 | 2825577、2974612、2766677、2955693、2918184、2959619 | 2882981、2773130、3060115、2733437、2821152、2822475 |

目录覆盖中位 349.59→363.92 微秒，持锁时多两次有界读取。打印 2936.94→2821.81 微秒，先后有快有慢，不能认定提速。每个选中小稿的作业最多多留 64 KiB，复核时另用至多 65537 字节，读文件可能改变访问时间。

## 外验

在有配套 rt 和离线依赖的独立 Mac 工作树根跑。沙盒内两架构宿主各过 233 项，手动项另过 10 项。这里还包括查预设进程号的 review_unrelated_note、only_registered_dead_drafts 和调用系统 true 的 what_a_dead_process_left_aside_goes_back，这三项留外验。NT 只跑文件、共享、剪贴板，略过要求 release 的 TIFF 计时。

~~~bash
set -euo pipefail
unset KEAINIE_BASE_BATCH KEAINIE_TEST_OTHER_VOLUME KEAINIE_TEST_NAMES_AT KEAINIE_TEST_OUTPUT_CHILD KEAINIE_TEST_DROP_CLEANUP
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/early-mapped.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$TMPDIR" "$KEAINIE_BASE_TRASH_TEST"
cargo fmt --all --check
cd base
cargo fmt --all --check
for arch in aarch64 x86_64; do
    export KEAINIE_HOME="$work/home-$arch" KEAINIE_BASE_HOME="$work/home-$arch/base"
    mkdir -p "$KEAINIE_BASE_HOME"
    export CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER="env HOME=$KEAINIE_HOME"
    export CARGO_TARGET_X86_64_APPLE_DARWIN_RUNNER="$CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER"
    args=(--offline --locked -j 3 --target "$arch-apple-darwin")
    cargo build "${args[@]}" -p base-host
    cargo clippy "${args[@]}" --all-targets -- -D warnings
    cargo test "${args[@]}" -p base-host --lib -- --test-threads=1 --include-ignored --nocapture \
        files::remains:: calls::file_drop:: files::moves:: files::tests::cover_check:: print::
    cargo test "${args[@]}" -p base-nt --lib -- --test-threads=1 file::tests:: share::tests:: clipboard::
done
~~~

另在可丢弃的目录用真实应用打印到文件，选定旧稿后由另一进程改共享映射，结束作业前不刷新，检查是否拒绝和能否重新选址。目录覆盖另验外盘、网络卷和备份名被占。没有验证真实跨进程写、云端占位、盘满或断电。超过 64 KiB、只写不可读、第一次取正文前或读到一半改写、末次复核后再改写或换名都可能漏。目录恢复时若无法改名，改稿可能只剩临时名。
