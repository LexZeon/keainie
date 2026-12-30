// SPDX-License-Identifier: LGPL-2.1-or-later
//! 据 wowreg.c 的 LM、native_user、classes、from_low 和 from_high_deep，单量开键前选 32 位视图。
//! 路径已读进来，没查树、没开句柄。输出题名、次数、每次纳秒。
use base_nt::registry::view::{look, KEY_WOW64_64KEY};
use base_nt::Status;
use std::{hint::black_box, time::Instant};

fn main() -> Result<(), Status> {
    let wide = |s: &str| s.encode_utf16().collect::<Vec<_>>();
    let root = r"\REGISTRY\MACHINE";
    let software = r"\REGISTRY\MACHINE\SOFTWARE";
    let microsoft = format!(r"{software}\Microsoft");
    let node = format!(r"{software}\Wow6432Node");
    let run = r"Microsoft\Windows\CurrentVersion\Run\KeainieProbe";
    let fonts = r"Microsoft\Windows NT\CurrentVersion\Fonts";
    for (label, from, name, access, expected) in [
        ("run", "", format!(r"{software}\{run}"), 0, Some(format!(r"{node}\{run}"))),
        ("fonts", "", format!(r"{software}\{fonts}"), 0, None),
        ("node_fonts", "", format!(r"{node}\{fonts}"), 0, Some(format!(r"{software}\{fonts}"))),
        ("user", "", r"\REGISTRY\USER\.DEFAULT\Software".into(), 0, None),
        ("classes", root, r"SOFTWARE\Classes\CLSID".into(), 0, Some(format!(r"{software}\Classes\WOW6432Node\CLSID"))),
        ("low", &node, "Microsoft".into(), 0, None),
        ("high", &microsoft, r"Windows\CurrentVersion".into(), 0, None),
        ("explicit64", root, "SOFTWARE".into(), KEY_WOW64_64KEY, None),
    ] {
        let (from, name) = (wide(from), wide(&name));
        let choose = || look(black_box(&from), black_box(&name), black_box(access), true, false);
        if choose()? != expected.as_deref().map(wide) {
            eprintln!("{label} 选错了视图");
            return Err(Status::UNSUCCESSFUL);
        }
        for _ in 0..128 {
            drop(black_box(choose()?));
        }
        let times = 50_000;
        let start = Instant::now();
        for _ in 0..times {
            drop(black_box(choose()?));
        }
        let ns = start.elapsed().as_secs_f64() * 1e9 / f64::from(times);
        println!("{label} {times} {ns:.2}");
    }
    Ok(())
}
