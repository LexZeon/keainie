// SPDX-License-Identifier: LGPL-2.1-or-later
//! 和 tools/nt-answers/layouts.c 同题同格式。在主线程上只读地枚举，不需要 AppKit。
use base_nt::layout::{Dead, Table};
use std::io::{self, Write};

fn units(out: &mut impl Write, (n, text): (i32, Vec<u16>)) -> io::Result<()> {
    write!(out, "{n}:")?;
    for word in text.into_iter().take(n.unsigned_abs() as usize) {
        write!(out, "{word:04x}")?;
    }
    Ok(())
}

fn questions(out: &mut impl Write, t: &Table) -> io::Result<()> {
    let id = t.id;
    writeln!(out, "{id:08x}/load\t{:08x} {id:08X}", t.handle())?;
    let typed = |key: u32, m: u8, flags, dead: &mut Dead| {
        let mut keys = [0; 256];
        for n in 0..3 {
            keys[0x10 + n] = ((m >> n) & 1) << 7;
        }
        keys[0x14] = m >> 3;
        t.unicode(key, t.map(key, 0), &keys, 64, flags, dead)
    };
    // 苹果美式布局实测（研究记录 layouts）：合成以后仍有非零状态，出了字就不能报死键。
    if id == 0x409 {
        let mut dead = Dead::default();
        if typed(69, 6, 0, &mut dead) != (-1, vec![180, 0])
            || typed(88, 0, 4, &mut dead) != (2, vec![180, 120, 0])
            || typed(69, 0, 0, &mut dead) != (1, vec![233, 0])
            || typed(69, 6, 0, &mut dead) != (-1, vec![180, 0])
            || typed(0xe5, 0, 0, &mut dead) != (0, vec![0])
            || typed(69, 0, 0, &mut dead) != (1, vec![233, 0])
            || typed(65, 0, 0, &mut dead) != (1, vec![97, 0])
        {
            return Err(io::Error::other("美式布局死键、预览或合成结果不符"));
        }
    }
    for k in 0..256 {
        write!(out, "{id:08x}/key/{k:02x}\t")?;
        for kind in 0..6 {
            write!(out, "{:x},", t.map(k, kind))?;
        }
        for prefix in [0xe000, 0xe100] {
            for kind in [1, 3] {
                write!(out, "{:x},", t.map(k | prefix, kind))?;
            }
        }
        for bits in 0..4 {
            units(out, t.name((k | bits << 8) << 16, 64))?;
            write!(out, ",")?;
        }
        for m in 0..16 {
            units(out, typed(k, m, 4, &mut Dead::default()))?;
            write!(out, ",")?;
        }
        writeln!(out)?;
        write!(out, "{id:08x}/scan/{k:02x}\t")?;
        for lo in 0..256 {
            write!(out, "{:04x}", t.scan((k * 256 + lo) as u16))?;
        }
        writeln!(out)?;
    }
    for first in 1..255 {
        for m in 0..16 {
            let mut pending = Dead::default();
            if typed(first, m, 0, &mut pending).0 >= 0 {
                continue;
            }
            for k in 0..256 {
                write!(out, "{id:08x}/dead/{first:02x}.{m:x}/{k:02x}\t")?;
                for second in 0..16 {
                    let mut dead = pending;
                    units(out, typed(k, second, 4, &mut dead))?;
                    write!(out, "/")?;
                    units(out, typed(k, second, 0, &mut dead))?;
                    write!(out, ",")?;
                }
                writeln!(out)?;
            }
        }
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    for id in [0x409, 0x407, 0x40c, 0x40a, 0x419, 0x411] {
        match base_host::mac_layout::named(id) {
            Some((name, t)) => {
                eprintln!("{id:08x} {name} A={:x} 1={:x} Z={:x}", t.map(65, 0), t.map(49, 2), t.map(90, 0));
                questions(&mut out, &t)?;
            }
            None if id == 0x411 => questions(&mut out, &Table::build(id, [], |_, _, _| None))?,
            None => eprintln!("{id:08x} 无"),
        }
    }
    out.flush()
}
