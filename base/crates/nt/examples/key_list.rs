// SPDX-License-Identifier: LGPL-2.1-or-later
//! 据 ADR 0200、0262，量第一次列子键、再列和接着逐个查统计。每轮重新接种子。
use base_nt::registry::{Registry, KEY_BASIC_INFORMATION, KEY_FULL_INFORMATION, KEY_NODE_INFORMATION};
use base_nt::Status;
use std::{hint::black_box, sync::Arc, time::Instant};

fn main() -> Result<(), Status> {
    let wide = |s: &str| s.encode_utf16().collect::<Vec<_>>();
    let user = "S-1-5-21-0-0-0-1000";
    let path = wide(r"\Registry\Machine\Software\Classes");
    let source = Registry::new(user);
    let (parent, _) = source.create(None, &path, &[], 0, 0)?;
    let count = 2048;
    for i in 0..count {
        let name = wide(&format!("{{00000000-0000-0000-0000-{i:012x}}}"));
        let (key, _) = source.create(Some(&parent), &name, &[], 0, 0)?;
        key.set_value(&[], 3, &[7; 128])?;
        source.create(Some(&key), &wide("InprocServer32"), &[], 0, 0)?;
    }
    let seed = Arc::new(source.to_seed());
    drop((parent, source));
    for class in [KEY_BASIC_INFORMATION, KEY_NODE_INFORMATION, KEY_FULL_INFORMATION] {
        let mut times = [0.0; 3];
        let rounds = 12;
        for round in 0..=rounds {
            let registry = Registry::new(user);
            if !registry.attach_seed(seed.clone(), 77) {
                return Err(Status::UNSUCCESSFUL);
            }
            let parent = registry.open(None, &path, 0)?;
            for (time, kind) in times.iter_mut().zip([class, class, KEY_FULL_INFORMATION]) {
                let start = Instant::now();
                for index in 0..count {
                    black_box(parent.enumerate_key(index, kind)?);
                }
                if round != 0 {
                    *time += start.elapsed().as_secs_f64() * 1e6 / f64::from(rounds);
                }
            }
        }
        let [first, again, full] = times;
        println!("{count} {class} {first:.2} {again:.2} {full:.2}");
    }
    Ok(())
}
