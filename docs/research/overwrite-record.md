# 普通覆盖前核对系统属性（B200）

> 以下实测和输出来自 `e49210e3`。合入当前树后重跑的范围见第 1 批夜报。

[CreateFileW](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-createfilew) 规定，用 CREATE_ALWAYS 和 FILE_ATTRIBUTE_NORMAL 覆盖隐藏或系统文件要拒绝。
[ADR 0251](../adr/0251-file-attributes-and-times.md) 用 Mac 文件标志表示隐藏，系统位则存在文件的扩展属性里。
[前一轮](file-edges.md)在打开的文件上查这两位。这次复查 65f90a84，发现只要扩展属性记录少了一个字节，就能经另一个硬链接名清空原件。

## 复现

从 [NtSetInformationFile 入口](../../base/crates/host/tests/symlinks.rs)给内容为 `target` 的文件设系统位，读出底座写的 72 字节记录。
只把前 71 字节放回，再查属性，最后经硬链接 `copy` 走 NtCreateFile。改前 x86_64 的原有测试通过，新题报错。

```text
assertion `left == right` failed: copy，记录长 71，覆盖答 Ok((4, 3))
  left: "="
 right: "=target"
test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 53 filtered out; finished in 0.30s
```

等号后是从原名读回的内容。返回值里 4 是句柄，3 表示覆盖成功。本题主动改动临时盘上这一份记录，没量现实中记录损坏的频率。

## 怎样分辨

按 macOS 公开手册 listxattr(2)、getxattr(2)，[读属性](../../base/crates/host/src/winmeta.rs)和[清空前检查](../../base/crates/host/src/files.rs)共用同一份结果。

- 清单没有这个名字，或清单太长而按名取答 ENOATTR，照没有记录处理。列名字答 ENOTSUP 的卷仍用 Mac 自身属性。
- 已经列出这个名字却取不回、长度不符或版本不认识，普通覆盖答 C0000022，原件和记录都留下。这是底座保护本地文件的取舍。Windows 不用这份 Mac 记录。
- 查询仍能按 Mac 属性回答。目录自身的记录损坏也保留已读到的子项记号。[缓存](../adr/0255-remember-records-by-change-time.md)不记读取失败，避免查询一次后就当作没有记录。

## 回归

入口测试把记录分别改成 71 字节、73 字节和 72 字节的未知版本，逐一从硬链接、符号链接和原名覆盖。九次都检查原件、第二个名字、链接指向和邻居，每组结束后逐字节检查扩展属性。
另测属性名合计超过 256 字节时的缺记录、系统位、短记录、有效普通记录，以及目录自身记录损坏时的子项记号和读取次数。

两种宿主架构各过 18 项宿主单测、3 项文件身份、53 项链接和文件入口、35 项 NT 文件、目录和共享测试。另单跑目录计时题的断言，各过 1 项，共各 110 项。手动挂卷和跨进程设删除未跑。
以下为 x86_64 链接和文件入口测试的输出节选。

```text
test files_edges_normal_overwrite_needs_readable_attributes ... ok
test files_edges_normal_overwrite_preserves_hidden_and_system ... ok
test result: ok. 53 passed; 0 failed; 1 ignored; 0 measured; 1 filtered out; finished in 2.63s
```

从仓库根目录复跑两项属性单测和两项入口测试，含原有的隐藏和系统位测试。

```bash
set -e
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
mkdir -p "$CARGO_TARGET_DIR"
h=$(mktemp -d "$CARGO_TARGET_DIR/overwrite-test.XXXXXX")
trap 'rm -rf "${h:?}"' EXIT
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export KEAINIE_HOME="$h" TMPDIR="$h" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 RUST_TEST_THREADS=1
for a in x86_64 aarch64; do
  cargo test --locked --offline -j 3 --manifest-path base/Cargo.toml --target "$a-apple-darwin" -p base-host --lib -- winmeta::tests::normal_overwrite winmeta::tests::unreadable_record
  cargo test --locked --offline -j 3 --manifest-path base/Cargo.toml --target "$a-apple-darwin" -p base-host --test symlinks files_edges_normal_overwrite
done
```

## 沙盒外复验

只改现有的普通文件覆盖检查。没有改传入属性为零、其他属性组合、打开链接本身、改名替换和直接写数据的行为。
记录被整个移除、字节改动后仍能按原版本解析，或检查后别的进程才改属性，仍可能认不出来。未实测卷禁用扩展属性、网络卷和并发时序。

完整启动会访问工作区外的字体。获准后在有配套 rt 的 Mac 测试机从仓库根运行下段，对照[真机题](questions-for-windows.md#filesb200)。
查两种位数的 `Files/attrs_2_80`、`Files/attrs_4_80`、`Files/attrs_6_80` 是否都报 `e=5 len=3`，末行应为 `Files/clean` 和 0。这个题只查正常记录，坏记录用上面的宿主测试。

```sh
set -e
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
mkdir -p "$CARGO_TARGET_DIR"
h=$(mktemp -d "$CARGO_TARGET_DIR/overwrite-rt.XXXXXX")
trap 'rm -rf "${h:?}"' EXIT
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export KEAINIE_HOME="$h" TMPDIR="$h" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
bash night-tools/small.sh fclasses.c
base="$CARGO_TARGET_DIR/bin/keainie-base"
for a in x86_64 i686; do
  export KEAINIE_HOME="$h/home-$a"
  mkdir "$KEAINIE_HOME"
  "$a-w64-mingw32-gcc" -O1 -Wall -Wextra -Werror -static tools/nt-answers/filesedges.c -o "$h/filesedges-$a.exe"
  echo "$a"
  (cd "$KEAINIE_HOME" && "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$h/filesedges-$a.exe" && "$base" --stop 1)
done
```
