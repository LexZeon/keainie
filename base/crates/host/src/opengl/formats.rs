// SPDX-License-Identifier: LGPL-2.1-or-later
//! WGL_ARB_pixel_format 的编号属于 DC，不能跟着当前上下文变。ADR 0329 的两条路都在时取交集。
use super::*;

const COUNTS: [u8; 4] = [0, 2, 4, 8];

/// GL_ARB_framebuffer_object 的 RenderbufferStorageMultisample 允许向上取整。
/// MAX_SAMPLES 只是上界，还要看 RENDERBUFFER_SAMPLES，不能把 4 倍算作 2 倍。
unsafe fn supports(color: u32, samples: u8) -> bool {
    let mut fbo = 0;
    let mut names = [0; 2];
    glGenFramebuffers(1, &mut fbo);
    glBindFramebuffer(DRAW_FRAMEBUFFER, fbo);
    glGenRenderbuffers(2, names.as_mut_ptr());
    let mut ok = true;
    for (name, place, inside) in
        [(names[0], COLOR_ATTACHMENT0, color), (names[1], DEPTH_STENCIL_ATTACHMENT, DEPTH24_STENCIL8)]
    {
        glBindRenderbuffer(RENDERBUFFER, name);
        storage(inside, samples, (4, 4));
        let mut actual = -1;
        glGetRenderbufferParameteriv(RENDERBUFFER, 0x8cab, &mut actual);
        ok &= actual == i32::from(samples);
        glFramebufferRenderbuffer(DRAW_FRAMEBUFFER, place, RENDERBUFFER, name);
    }
    ok &= glCheckFramebufferStatus(DRAW_FRAMEBUFFER) == FRAMEBUFFER_COMPLETE;
    glDeleteFramebuffers(1, &fbo);
    glDeleteRenderbuffers(2, names.as_ptr());
    ok
}

pub(super) unsafe fn storage(inside: u32, samples: u8, (w, h): (u32, u32)) {
    if samples == 0 {
        glRenderbufferStorage(RENDERBUFFER, inside, w as i32, h as i32);
    } else {
        glRenderbufferStorageMultisample(RENDERBUFFER, samples.into(), inside, w as i32, h as i32);
    }
}

impl Format {
    pub(super) fn color(self) -> u32 {
        if self.float {
            RGBA16F
        } else if self.srgb {
            SRGB8_ALPHA8
        } else {
            RGBA8
        }
    }
}

type Caps = [[bool; 3]; 4];

/// 在临时上下文里试，既不碰程序的绑定，也不取走它的 GL 错误。
unsafe fn probe(native: *mut Native) -> Option<Caps> {
    let before = active();
    let caps = bind(native).then(|| {
        let mut max = 0;
        glGetIntegerv(0x8d57, &mut max);
        COUNTS.map(|n| [RGBA8, SRGB8_ALPHA8, RGBA16F].map(|color| i32::from(n) <= max && supports(color, n)))
    });
    bind(before);
    Native::destroy(native);
    caps
}

fn intersection(mut left: Caps, right: Caps) -> Caps {
    for (row, next) in left.iter_mut().zip(right) {
        for (bit, supported) in row.iter_mut().zip(next) {
            *bit &= supported;
        }
    }
    left
}

fn enumerate(caps: Caps) -> Vec<Format> {
    let mut all = FORMATS.to_vec();
    for (samples, [linear, srgb, float]) in COUNTS.into_iter().zip(caps) {
        if samples != 0 && linear {
            all.extend(FORMATS.map(|f| Format { samples, ..f }));
        }
        if srgb && linear {
            all.extend(FORMATS.map(|f| Format { samples, srgb: true, ..f }));
        }
        // WGL_ARB_pixel_format_float：RGBA 四通道各 16 位。GL 的浮点附件是线性的。
        if float {
            all.extend(FORMATS.iter().filter(|f| f.alpha != 0).map(|f| Format {
                samples,
                float: true,
                alpha: 16,
                ..*f
            }));
        }
    }
    all
}

pub(super) fn all() -> &'static [Format] {
    static ALL: OnceLock<Vec<Format>> = OnceLock::new();
    ALL.get_or_init(|| unsafe {
        let mode = std::env::var("KEAINIE_BASE_GL").ok();
        let mut common = None;
        let null = std::ptr::null_mut();
        if mode.as_deref() != Some("apple") {
            if let Some(caps) = mesa::create(false, null).and_then(|p| probe(p)) {
                if mode.as_deref() == Some("mesa") {
                    return enumerate(caps);
                }
                common = Some(caps);
            }
        }
        for profile in [Profile::Core, Profile::Legacy] {
            if let Some(caps) = Native::apple(profile, null).and_then(|p| probe(p)) {
                common = Some(common.map_or(caps, |old| intersection(old, caps)));
            }
        }
        enumerate(common.unwrap_or_default())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choose_only_shared_counts() {
        let a = [[true; 3], [true; 3], [true, true, false], [false; 3]];
        let b = [[true, true, false], [false; 3], [true; 3], [true; 3]];
        let common = intersection(a, b);
        assert_eq!(common, intersection(b, a));
        let all = enumerate(common);
        assert_eq!(all.len(), 64);
        assert!(all.iter().all(|f| !f.float && matches!(f.samples, 0 | 4)));
    }

    #[test]
    fn exact_counts_and_pairs() {
        let all = enumerate([[true; 3], [false; 3], [true, true, false], [false; 3]]);
        assert_eq!(all.len(), 72);
        assert_eq!(all[..16], FORMATS);
        assert!(all.iter().all(|f| matches!(f.samples, 0 | 4)));
        for (i, f) in all.iter().enumerate() {
            assert!(!all[..i].contains(f));
            if !f.float {
                assert!(all.contains(&Format { srgb: !f.srgb, ..*f }));
            }
            let d = describe(*f);
            assert_eq!((d[108], d[112], d[132]), (u8::from(f.samples > 0), f.samples, u8::from(f.srgb)));
            assert_eq!(d[9], if f.float { 64 } else { 32 });
            assert_eq!(&d[48..52], &if f.float { 0x21a0u32 } else { 0x202b }.to_le_bytes());
        }
        assert_eq!(enumerate(Caps::default()), FORMATS);
    }
}
