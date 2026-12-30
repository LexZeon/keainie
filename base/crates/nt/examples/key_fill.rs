// SPDX-License-Identifier: LGPL-2.1-or-later
//! 据 ADR 0198、0338 和宿主 open_key_with 的顺序，量开键后判断是否要补值的时间。只用内存里的树。
use base_nt::registry::{Key, Registry, FONTS_KEY, REG_OPTION_VOLATILE};
use base_nt::{system_keys::ZONE, Status};
use std::{hint::black_box, time::Instant};

fn kinds(key: &Key) -> [bool; 4] {
    let preload = key.is_keyboard_preload();
    let fonts = key.is_fonts();
    [preload, fonts, !fonts && key.is_font_replacements(), key.is_at(ZONE)]
}

fn measure<T>(label: &str, mut run: impl FnMut() -> Result<T, Status>) -> Result<(), Status> {
    for _ in 0..256 {
        black_box(run()?);
    }
    let times = 50_000;
    let start = Instant::now();
    for _ in 0..times {
        black_box(run()?);
    }
    let ns = start.elapsed().as_secs_f64() * 1e9 / f64::from(times);
    println!("{label} {times} {ns:.2}");
    Ok(())
}

fn main() -> Result<(), Status> {
    let user = "S-1-5-21-0-0-0-1000";
    let wide = |s: &str| s.encode_utf16().collect::<Vec<_>>();
    let registry = Registry::new(user);
    let root = r"\Registry\Machine\Software";
    let software = registry.open(None, &wide(root), 0)?;
    let make = |path: &str| {
        let mut key = registry.open(None, &wide(r"\Registry"), 0)?;
        for part in path.split('\\').skip(2) {
            key = registry.create(Some(&key), &wide(part), &[], 0, REG_OPTION_VOLATILE)?.0;
        }
        Ok::<_, Status>(key)
    };
    let server = format!(r"{root}\Classes\CLSID\{{00000000-0000-0000-0000-000000000001}}\InprocServer32");
    let plain = make(&server)?;
    let similar = make(&format!(r"{root}\Classes\Fonts"))?;
    let keyboard = make(&format!(r"\Registry\User\{user}\Keyboard Layout\Preload"))?;
    let fonts = make(FONTS_KEY)?;
    let replacements = make(&format!(r"\Registry\User\{user}\Software\Wine\Fonts\Replacements"))?;
    let zone = make(ZONE)?;
    for (label, key, expected) in [
        ("ordinary", plain, [false; 4]),
        ("same_leaf", similar, [false; 4]),
        ("keyboard", keyboard, [true, false, false, false]),
        ("fonts", fonts, [false, true, false, false]),
        ("replacements", replacements, [false, false, true, false]),
        ("zone", zone, [false, false, false, true]),
    ] {
        if kinds(&key) != expected {
            return Err(Status::UNSUCCESSFUL);
        }
        measure(label, || Ok(kinds(black_box(&key))))?;
    }
    for (label, from, name) in [("relative", Some(&software), wide("cLASSES")), ("absolute", None, wide(&server))] {
        measure(label, || registry.open(from, black_box(&name), 0).map(|key| kinds(&key)))?;
    }
    Ok(())
}
