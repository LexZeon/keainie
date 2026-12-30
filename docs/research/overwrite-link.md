# 覆盖符号链接本身时检查哪一端（B200）

> 以下实测和输出来自 `e49210e3`。合入当前树后重跑的范围见第 1 批夜报。

微软 [CreateFileW](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-createfilew) 规定，CREATE_ALWAYS 加 FILE_ATTRIBUTE_NORMAL 遇到隐藏或系统文件要拒绝。
[符号链接对文件操作的影响](https://learn.microsoft.com/windows/win32/fileio/symbolic-link-effects-on-file-systems-functions) 说明 FILE_FLAG_OPEN_REPARSE_POINT 选中链接自己。
[ADR 0251](../adr/0251-file-attributes-and-times.md) 在 Mac 上用 UF_HIDDEN 和扩展属性分别记这两位。

## 复查 65f90a84

[原来的测试](overwrite-record.md)经过符号链接覆盖目标文件。直接覆盖链接时，宿主用 open(2) 的 O_SYMLINK 打开链接，
到 empty_instead_of 才把它换成空文件。原来的属性检查只认普通文件，链接走不到。丢的是链接和它自己的属性，目标文件内容还在。

[新题](../../base/crates/host/tests/symlinks.rs)从 NtSetInformationFile 第 4 类设属性，再调用 NtCreateFile。
改前先在 aarch64 试隐藏，再在 x86_64 把系统位排在第一项。等号表示普通文件，后面为空表示长度为零。两次原输出节选如下。

```text
assertion `left == right` failed: lf 属性 2，覆盖答 Ok((4, 3))
  left: "="
 right: "->f.txt"
test result: FAILED. 2 passed; 1 failed

assertion `left == right` failed: lf 属性 4，覆盖答 Ok((4, 3))
  left: "="
 right: "->f.txt"
test result: FAILED. 3 passed; 1 failed
```

[open_existing_with](../../base/crates/host/src/files.rs) 对打开的文件描述符查类型。普通文件和符号链接都在清空或替换之前走同一个属性检查，不重新按路径找。
范围仍限 FILE_OVERWRITE_IF 和属性 0x80。没改其他属性组合、改名替换、目录和直接写入。

## 核对

- 链接指向原稿和指向缺名各测隐藏、系统、两者都有。六次均答 C0000022，文件号、指向和属性不变，原稿仍为 target，缺名没有新建。
- 给链接自己另建硬链接，把它的属性记录写成 71 字节。经第二名覆盖被拒，两名仍指向同一个链接，原稿在。
- 只有另一端带系统位时照常覆盖。跟过去清空目标，链接仍报 404。直接覆盖普通链接，原目标仍报 4，内容仍为 second!。

两种 Mac 架构各过 NT 文件 18、宿主属性 12、文件身份 3、链接入口 60 项。旧题仍有 0x33 未实现用法的提示。聚焦五题各过一遍，输出节选如下。

```text
test files_edges_normal_overwrite_keeps_a_link_with_a_short_record ... ok
test files_edges_normal_overwrite_checks_only_the_opened_end ... ok
test files_edges_normal_overwrite_preserves_protected_links ... ok
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 58 filtered out
```

## 复跑

从仓库根运行。末行另验跨进程用例，只在沙盒外运行。手动建卷、网络卷和属性检查后另一进程再改属性未验。
Windows 两种位数的[补题](questions-for-windows.md#linkattrsb200)仅编过。要核对原有 Windows 入口题，另在有 rt、获准读取系统字体的机器运行第二段。

```bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
mkdir -p target-cx
h=$(mktemp -d "$CARGO_TARGET_DIR/linkattrs.XXXXXX")
trap 'rm -rf "${h:?}"' EXIT
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_HOME="$h" TMPDIR="$h"
for a in aarch64 x86_64; do
    cargo test -j 3 --manifest-path base/Cargo.toml --target "$a-apple-darwin" -p base-host --test symlinks -- files_edges_normal_overwrite --test-threads=3
done
cargo test -j 3 --manifest-path base/Cargo.toml --target x86_64-apple-darwin -p base-host --test symlinks -- --exact a_deletion_set_by_another_process_never_takes_the_last_name
```

下限按 small.txt，两种位数 linkroot 各 139、deleting 各 16、rename 各 95、fclasses 分别 452 和 455。脚本打印的细账目录另行核对和清理。

```sh
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
mkdir -p target-cx
h=$(mktemp -d "$CARGO_TARGET_DIR/linkattrs-rt.XXXXXX")
trap 'rm -rf "${h:?}"' EXIT
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_HOME="$h" TMPDIR="$h"
bash night-tools/small.sh linkroot.c deleting.c rename.c fclasses.c
```
