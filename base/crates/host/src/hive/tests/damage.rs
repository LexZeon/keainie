// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0318 第 1、4、6 条。账本截到任意长、坏任意一处（固定种子），重开：
//! 不崩；看到的只能是某一笔写完时的样子；坏处以前的整笔一笔不少；少收了的，原件要留着。
use super::*;

/// xorshift64*，固定种子
struct Dice(u64);
impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// 写到第几个字节时整个是什么样子
type Steps = Vec<(u64, Vec<u8>)>;

fn seen(r: &Registry) -> Vec<u8> {
    r.tree(&plain(), false)
}

/// 建、改、删、改名都有，名字有中文、空格，有只差大小写的值名。`tree` 时中间压过一次
fn build(folder: &Folder, tree: bool) -> (Vec<u8>, Steps, u64) {
    let r = process(folder);
    let mut steps: Steps = vec![(0, seen(&r))];
    let mut step = |r: &Registry| steps.push((book(folder).end(), seen(r)));
    make(&r, r"\Vendor", 0);
    step(&r);
    let mut from = 0;
    for i in 0..24_u8 {
        if tree && i == 12 {
            set(&r, r"\Vendor", "很长", &vec![7; LONG as usize]);
            step(&r);
            assert!(book(folder).shorten(&plain).unwrap().is_some());
            r.fresh();
            from = book(folder).head.word(TREE).load(Ordering::Acquire) - 1;
            step(&r);
        }
        let key = format!(r"\Vendor\键 {}", i % 5);
        match i % 6 {
            0 => drop(make(&r, &key, 0)),
            1 => set(&r, r"\Vendor", "Name", &[i; 30]),
            2 => set(&r, r"\Vendor", "name 名", &vec![i; 700]),
            3 => {
                make(&r, &key, 0);
                step(&r);
                set(&r, &key, "v", &[i]);
            }
            4 => {
                let one = r.open(None, &path(r"\Vendor"), 0).unwrap();
                let _ = r.delete_value(&one, &wide("Name"));
            }
            _ => {
                make(&r, r"\Vendor\旧名", 0);
                step(&r);
                let one = r.open(None, &path(r"\Vendor\旧名"), 0).unwrap();
                r.rename(&one, &wide(&format!("新名{i}"))).unwrap();
            }
        }
        step(&r);
    }
    drop(r);
    (std::fs::read(folder.ledger()).unwrap(), steps, from)
}

/// 弄坏一处，答从账的第几个字节起不能信了；坏在首页的答空
fn hurt(bytes: &mut Vec<u8>, end: u64, dice: &mut Dice) -> (String, Option<u64>) {
    let used = HEAD + end;
    let at = if dice.below(4) == 0 { dice.below(64) } else { HEAD + dice.below(end) };
    let what = match dice.below(5) {
        0 => {
            let at = if dice.below(8) == 0 { dice.below(HEAD) } else { HEAD + dice.below(end) };
            bytes.truncate(at as usize);
            (format!("截到 {at}"), at)
        }
        1 => {
            let to = (at + 1 + dice.below(4096)).min(used);
            bytes[at as usize..to as usize].fill(0);
            (format!("{at} 到 {to} 变成零"), at)
        }
        2 => {
            let to = (at + 1 + dice.below(64)).min(used);
            for byte in &mut bytes[at as usize..to as usize] {
                *byte = dice.next() as u8;
            }
            (format!("{at} 到 {to} 乱写"), at)
        }
        _ => {
            let bit = dice.below(8);
            bytes[at as usize] ^= 1 << bit;
            (format!("{at} 第 {bit} 位"), at)
        }
    };
    (what.0, what.1.checked_sub(HEAD))
}

/// 平常各喂这么多。2026-12-30 各喂过 2500 份
const ROUNDS: u64 = 100;

fn damaged(name: &str, tree: bool, reboot: bool) {
    let made = Folder::new(name);
    let (whole, steps, tree_at) = build(&made, tree);
    let end = steps.last().unwrap().0;
    let mut dice = Dice(0x4b4e_0001 + u64::from(tree) * 2 + u64::from(reboot));
    let (mut wrong, mut refused, mut less, mut same) = (Vec::new(), Vec::new(), 0, 0);
    for round in 0..ROUNDS {
        let folder = Folder::new(name);
        let mut bytes = whole.clone();
        if reboot {
            bytes[BOOT * 8] ^= 1;
        }
        let (what, from) = hurt(&mut bytes, end, &mut dice);
        std::fs::write(folder.ledger(), &bytes).unwrap();
        let r = Arc::new(plain());
        let opened = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            attach(&r, &folder.0, plain, || false, false, |_, _| ()).map(drop)
        }));
        let kept = || {
            std::fs::read_dir(&folder.0)
                .unwrap()
                .filter(|one| std::fs::read(one.as_ref().unwrap().path()).unwrap() == bytes)
                .count()
        };
        match opened {
            Err(_) => wrong.push(format!("第 {round} 份（{what}）：崩了")),
            Ok(Err(error)) => {
                // 打不开的，原件一个字节也不能动
                if std::fs::read(folder.ledger()).unwrap() != bytes {
                    wrong.push(format!("第 {round} 份（{what}）：没接上，原件却变了"));
                }
                refused.push(format!("{what}：{error}"));
            }
            Ok(Ok(())) => {
                let now = seen(&r);
                let Some(which) = steps.iter().rposition(|(_, state)| *state == now) else {
                    wrong.push(format!("第 {round} 份（{what}）：不是哪一笔写完时的样子"));
                    continue;
                };
                // 坏在树里，树以前的账还在，退到树以前是对的
                let good = from.map_or(0, |from| steps.iter().rposition(|(end, _)| *end <= from).unwrap());
                if which < good {
                    wrong.push(format!("第 {round} 份（{what}）：该有 {good} 笔，只剩 {which} 笔"));
                }
                if which + 1 < steps.len() {
                    less += 1;
                    if kept() == 0 {
                        wrong.push(format!("第 {round} 份（{what}）：少收了，没留原件"));
                    }
                } else {
                    same += 1;
                }
                // 再开一回还是这样，接着能写
                set(&r, r"", "after", b"1");
                let now = seen(&r);
                drop(r);
                if seen(&process(&folder)) != now {
                    wrong.push(format!("第 {round} 份（{what}）：再开一回变了"));
                }
            }
        }
    }
    // 旧账的长度坏了、分不清后面还有没有的，宁可不开也不猜（ADR 0391）
    println!(
        "{name}：{ROUNDS} 份，树在 {tree_at}，一笔不少 {same}，少收 {less}，不肯开 {}：{refused:#?}",
        refused.len()
    );
    assert!(wrong.is_empty(), "{} 份不对：{:#?}", wrong.len(), &wrong[..wrong.len().min(20)]);
}

#[test]
fn entries_same_boot() {
    damaged("damage-entries", false, false);
}
#[test]
fn entries_next_boot() {
    damaged("damage-entries-boot", false, true);
}
#[test]
fn tree_same_boot() {
    damaged("damage-tree", true, false);
}
#[test]
fn tree_next_boot() {
    damaged("damage-tree-boot", true, true);
}
