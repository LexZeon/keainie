# 重开注册表时，文件没变短也可能少一笔（B137⑤）

[ADR 0318 第 1、4～6 条](../adr/0318-one-registry-as-a-ledger.md)要求写好再公布账尾，压短时保住已有设置，丢弃坏尾前留一份原件。
[regshare 的真机答案](../../tools/nt-answers/regshare/windows-2025.tsv)里，child_reads、child_writes 和 died 记录了别的进程读到的值。
本轮只改底座自己的存盘和重开检查，Windows 接口、盘上格式都没变。

## 复查

[检查文件长度](ledger-same-boot.md)能发现少抄一个字节。[检查树头](ledger-tree-header.md)能排除普通改值。
复查 1cd6665e 时发现另一种情况。底座预先写零占地方，长度足够也可能有一笔全是零。逐笔读时遇到坏账会停，
原先查易失键和压短都没看停在哪。新值仍接到首页写的账尾，下次打开在同一处停下，就读不到新值了。

[实盘回归](../../base/crates/host/src/hive.rs)在每个临时目录里单独建账，关掉所有使用者后才改内容，保留开机号。修前先在 aarch64 跑前三题，第四题在第一轮修完后单独加测。

| 情形 | 修前 | 修后 |
|---|---|---|
| 树后有 two，下一笔全为零，再写 four | 写成功，重开查 four 答 `Err(Status(3221225524))` | 账尾从 618 回到 532。重开读回 four，树位置不变 |
| 易失键后的一笔坏一个字节，再后面有一笔完整的 | 压短换了文件，原件副本数 0 | 核对到 222，原账尾 400。留全本才压短，旧值 one 还在，易失键已去掉 |
| 另一份打开持有共享锁，尾账超过 64 KiB，最后一笔校验不合 | 接入答 Ok | 接入答 InvalidData，文件逐字节不变。放锁后独占恢复，另测短尾同样通过 |
| 已压短，首页的树位置清零。树后有 two，再后有未公布的 unfinished | 树里的 one 答 `Err(Status(3221225524))` | 找回原树、one 和 two，账尾不变，没把 unfinished 当成已写好 |

前三题修前输出和补题修前的读值结果如下。

```text
test result: FAILED. 0 passed; 3 failed; 0 ignored; 0 measured; 799 filtered out; finished in 0.04s
test hive::tests::same_boot_missing_tree_position ... FAILED
  left: Err(Status(3221225524))
 right: Ok([111, 110, 101])
```

## 现在怎样接账

- [打开账本](../../base/crates/host/src/hive.rs)时，先看最后一棵树，再取已公布的账尾。共享打开最后才读文件长度，免得把别人刚追加的记录跟旧文件长度比。
- [拆账](../../base/crates/nt/src/registry/ledger.rs)要走完这段。独占时把原先查易失键的那次扫描提前到改首页以前。即使已找到易失键，仍核对剩余记录。头一笔是树而首页却说没有，不能按普通记录跳过。
- 上面两种错误在独占时都重查到已公布的账尾。坏处以后的字节只留在副本里，不跳过坏处接着执行。两项测试把副本连首页逐字节跟送入的文件比。目录只读时，等长坏账也要原样留下，建不了副本就停。
- 共享时不能修，接入失败，等独占再处理。正常共享打开多读和核对一遍树后的账。独占时要压短才重读这段。
- 同一次开机仍不逐字节复查已指明的整棵树。树头正确、内部损坏的情况仍可能漏掉。没模拟断电、盘满、在用文件被外部改写。共享锁用同一进程独立打开两个文件描述符测。

## 实测

底座格式、双架构全目标 clippy（-D warnings）通过。aarch64 单跑同次开机、留副本和树头共 `13 passed; 0 failed`。两边都跑了以下测试，各组 0 failed。

| 架构 | 注册表、种子、名字和重启待办等 | 账本、键调用、运行时登记和重启 | 另带 rt 跑登记 | 监看入口 |
|---|---:|---:|---:|---:|
| aarch64 | 71 | 67 | 2 | 8 |
| x86_64 | 71 | 70 | 3 | 8 |

按资源限制跳过会起 400 个线程的 one_of_many_goes_on_with_what_was_left。没跑 x86_64 单量空待办的 cost_of_an_empty_day。
本轮开始时 target-cx 已有 1816 MiB。接入脚本收下本轮代码和夜报前十（68ed96aa，标为 self-d-044）后，目录清空。用新测试家补跑三题，按 small.txt 的答案逐行独立复核，重复行只按真机出现次数计分。全部达到原下限。

| 题 | 64 位相符行数 | 32 位相符行数 |
|---|---:|---:|
| reglink.c | 46/46 | 46/46 |
| wowreg.c | 226/232 | 300/304 |
| wowmark.c | 303/362 | 270/362 |

日志报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。没跑跨进程 regshare.c。
自动审批先后拒绝清理单测临时目录、小题细账及其临时目录，两次均返回 Rejected("approval request failed")，未说明原因，未重试。前一批已不在，小题脚本建的测试盘已清，余下 1916 KiB 见夜报。

### 共享打开增加多少时间

x86_64 release，同一个已打开的热文件，无树，账尾已取到。旧段只问文件长度、比账尾，新段随后还读这段账并调用 valid_tail。每笔 256 字节，先预热，两种次序交替 12 对，每次 500 回，表里是单回微秒的中位数。没计打开文件、等锁、接上注册表或启动程序。

| 树后字节数 | 旧段 | 新段 |
|---:|---:|---:|
| 0 | 0.390 | 0.388 |
| 4096 | 0.386 | 1.601 |
| 65536 | 0.390 | 12.804 |

## 沙盒外复测

在有足够空间、rt、night-tools 和两套 MinGW 的工作树根执行。最后一题要跨进程，对照 small.txt 两种位数各应有 48 行。小题脚本会另留细账，检查后清掉。

```sh
(
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_NET_OFFLINE=true
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_NTDLL="$PWD/rt/lib/wine/x86_64-windows/ntdll.dll"
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/ledger-tail.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
(
cd base
cargo fmt --all --check
for arch in aarch64 x86_64; do
  t="$arch-apple-darwin"
  cargo clippy -j 3 --all-targets --locked --target "$t" -- -D warnings
  cargo test -j 3 --locked --target "$t" -p base-nt --lib -- registry:: registrar:: seed:: names::tests:: reboot:: --test-threads=1
  cargo test -j 3 --locked --target "$t" -p base-host --lib -- hive::tests:: calls::keys::tests:: runtime_registry:: reboot:: --test-threads=1 --skip one_of_many_goes_on_with_what_was_left
  cargo test -j 3 --locked --target "$t" -p base-host --lib -- runtime_registry:: --ignored --test-threads=1
  cargo test -j 3 --locked --target "$t" -p base-host --test key_watches -- --test-threads=1
done
)
for q in reglink.c wowreg.c wowmark.c regshare.c; do bash night-tools/small.sh "$q"; done
)
```

<details>
<summary>单独复测共享打开的核对段</summary>

仓库根执行。直接取本次的两个方法，链接底座的流水账读写代码。只写临时账本，不启动 Windows 程序。

```bash
(
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/ledger-cost.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home"
mkdir "$KEAINIE_HOME"
bench="$TMPDIR/ledger-cost"
mkdir -p "$bench/src"
cat > "$bench/Cargo.toml" <<EOF
[workspace]
[package]
name = "ledger-cost"
version = "0.1.0"
edition = "2021"
[dependencies]
base-nt = { path = "$PWD/base/crates/nt" }
EOF
(
cat <<'RS'
use std::{fs::File, hint::black_box, io, os::unix::fs::FileExt, time::Instant};
use base_nt::registry::ledger;
struct Book { file: File }
const HEAD: u64 = 16384;
impl Book {
RS
sed -n '/^    fn bytes(&self, from:/,/^    }$/p; /^    fn valid_tail(/,/^    }$/p' base/crates/host/src/hive.rs
cat <<'RS'
}
fn main() -> io::Result<()> {
    let path = std::env::temp_dir().join("cost.ledger");
    let book = Book { file: File::options().create(true).truncate(true).read(true).write(true).open(&path)? };
    let mut row = Vec::new();
    let write = |size, bytes: &mut Vec<u8>| ledger::Entry {
        path: r"MACHINE\Software\Vendor".encode_utf16().collect(),
        time: 5, what: ledger::What::Set { name: vec![86], kind: 3, data: vec![1; size] }
    }.write(bytes);
    write(0, &mut row);
    let data = 256 - row.len();
    row.clear();
    write(data, &mut row);
    for n in [0, 16, 256] {
        let tail = row.repeat(n);
        let end = tail.len() as u64;
        book.file.set_len(HEAD + end)?;
        book.file.write_all_at(&tail, HEAD)?;
        let measure = |check: bool| -> io::Result<f64> {
            let start = Instant::now();
            for _ in 0..500 {
                let end = black_box(end);
                if end > book.file.metadata()?.len().saturating_sub(HEAD)
                    || (check && !book.valid_tail(0, end, None)?) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
            }
            Ok(start.elapsed().as_secs_f64() * 1e6 / 500.0)
        };
        measure(false)?;
        measure(true)?;
        let mut times = [Vec::new(), Vec::new()];
        for i in 0..12 {
            for k in [i % 2, 1 - i % 2] {
                times[k].push(measure(k == 1)?);
            }
        }
        print!("{end} 字节");
        for t in &mut times {
            t.sort_by(f64::total_cmp);
            print!(" {:.3}", (t[5] + t[6]) / 2.0);
        }
        println!(" 微秒");
    }
    std::fs::remove_file(path)
}
RS
) > "$bench/src/main.rs"
cargo run --offline --manifest-path "$bench/Cargo.toml" -j 3 --release --target x86_64-apple-darwin
)
```

</details>
