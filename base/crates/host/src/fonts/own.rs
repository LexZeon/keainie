// SPDX-License-Identifier: LGPL-2.1-or-later
//! 程序自己带来的字体（文档「AddFontMemResourceEx」「RemoveFontMemResourceEx」「AddFontResourceExW」「RemoveFontResourceExW」）：
//! 只有这个进程看得见，放在内存里，不动 Mac 的字体。照真 Windows 的 `Window/memfont_*`：
//!
//! - 内存里来的列不出来，按名字要得到；文件里来的列得出来，带 FR_NOT_ENUM 的除外。
//! - 和装好的重名、一样合适，用程序自己的；拿走以后，用着它的 HFONT 也马上换回别的（加进来也一样，早就建好的 HFONT 认得出新加的）。
//! - 同一个文件加两遍要拿走两遍；标志不一样的拿不走。文件里有几个字体答几个，一张表也不全的不收。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, PoisonError, RwLock};

use base_nt::font::{self, Face, Listed};

use super::Known;
use crate::glyphs;

/// 列不出来（FR_NOT_ENUM）
pub const NOT_ENUM: u32 = 0x20;
/// 只给自己用（FR_PRIVATE）
pub const PRIVATE: u32 = 0x10;

/// 程序自己带来的字体的号从这里起，和装好的错开；一个号只用一回
pub(super) const FIRST: usize = 1 << 32;

pub(super) struct Own {
    pub known: Known,
    pub glyphs: Arc<glyphs::Data>,
    listed: bool,
    pub face: OnceLock<Option<Arc<Face>>>,
    pub hinter: OnceLock<Option<Arc<super::Hinter>>>,
    pub row: OnceLock<Option<Listed>>,
}

/// 一回加进来的：答给程序的号、从哪个文件来的（路径、标志；内存里来的没有）、加了几遍、里头的字体
struct Batch {
    id: u64,
    file: Option<(PathBuf, u32)>,
    times: u32,
    fonts: Vec<(usize, Arc<Own>)>,
}

struct Batches {
    next: usize,
    all: Vec<Batch>,
}

static OWN: RwLock<Batches> = RwLock::new(Batches { next: 0, all: Vec::new() });
/// 改过几回：挑过的字体留着的那份照它作废
static CHANGES: AtomicU64 = AtomicU64::new(0);

pub(super) fn changes() -> u64 {
    CHANGES.load(Ordering::Acquire)
}

/// 现在有的，后加的在前。家族同名时按安装序号挑，见 Named::tie。
pub(super) fn all() -> Vec<(usize, Arc<Own>)> {
    let own = OWN.read().unwrap_or_else(PoisonError::into_inner);
    own.all.iter().rev().flat_map(|b| b.fonts.iter().cloned()).collect()
}

/// 现在有的里头，列字体列得出来的，先加的在前
pub(super) fn enumerable() -> Vec<(usize, Arc<Own>)> {
    let own = OWN.read().unwrap_or_else(PoisonError::into_inner);
    own.all.iter().flat_map(|b| b.fonts.iter().filter(|f| f.1.listed).cloned()).collect()
}

pub(super) fn at(index: usize) -> Option<Arc<Own>> {
    if index < FIRST {
        return None;
    }
    let own = OWN.read().unwrap_or_else(PoisonError::into_inner);
    own.all.iter().flat_map(|b| &b.fonts).find(|f| f.0 == index).map(|f| f.1.clone())
}

impl Own {
    pub fn read(&self, at: u64, n: usize) -> Option<Vec<u8>> {
        read(&self.glyphs.bytes, at, n)
    }
}

pub(super) fn read(bytes: &[u8], at: u64, n: usize) -> Option<Vec<u8>> {
    let at = usize::try_from(at).ok()?;
    Some(bytes.get(at..at.checked_add(n)?)?.to_vec())
}

/// 一份字体文件里的字体；有一个不全就都不要
fn parse(bytes: Vec<u8>, path: &Path, listed: bool) -> Vec<Own> {
    let bytes = Arc::new(bytes);
    let mut out = Vec::new();
    for (which, directory) in font::directories(&mut |at, n| read(&bytes, at, n)).into_iter().enumerate() {
        if !directory.fits(bytes.len() as u64) {
            return Vec::new();
        }
        let known = Known::parse(path, directory, &mut |at, n| read(&bytes, at, n));
        let Some(known) = known else { return Vec::new() };
        let postscript = known.naming.postscript.clone();
        let glyphs = Arc::new(glyphs::Data::new(bytes.clone(), which, postscript));
        out.push(Own { known, glyphs, listed, face: OnceLock::new(), hinter: OnceLock::new(), row: OnceLock::new() });
    }
    out
}

fn add(fonts: Vec<Own>, file: Option<(PathBuf, u32)>) -> Option<(u64, usize)> {
    if fonts.is_empty() {
        return None;
    }
    let mut own = OWN.write().unwrap_or_else(PoisonError::into_inner);
    // Window/memfont_file_0：同一路径、同一组标志只列一次。读文件和解析期间
    // 另一条线程也能装它，所以落表时在写锁里再查一次，不重复分号或作废名单。
    if let Some((path, flags)) = &file {
        if let Some(b) = own.all.iter_mut().find(|b| b.is(path, *flags)) {
            b.times = b.times.checked_add(1)?;
            return Some((b.id, b.fonts.len()));
        }
    }
    let first = own.next;
    own.next += fonts.len();
    let count = fonts.len();
    let fonts = fonts.into_iter().enumerate().map(|(k, f)| (FIRST + first + k, Arc::new(f))).collect();
    // 答给程序的号：不是 0、一个号只用一回
    let id = (first as u64 + 1) << 4;
    own.all.push(Batch { id, file, times: 1, fonts });
    CHANGES.fetch_add(1, Ordering::Release);
    Some((id, count))
}

/// 加内存里的一份字体：答句柄、几个字体；认不出答 None
pub fn add_memory(bytes: Vec<u8>) -> Option<(u64, usize)> {
    add(parse(bytes, Path::new(""), false), None)
}

/// 拿走 [`add_memory`] 加的；不认得这个句柄答假
pub fn remove_memory(id: u64) -> bool {
    remove(|b| b.id == id && b.file.is_none())
}

/// 加 `path` 这个文件里的字体，答有几个；已经照一样的标志加过的多记一遍，不再读文件。认不出答 0
pub fn add_file(path: &Path, flags: u32) -> usize {
    {
        let mut own = OWN.write().unwrap_or_else(PoisonError::into_inner);
        if let Some(b) = own.all.iter_mut().find(|b| b.is(path, flags)) {
            let Some(next) = b.times.checked_add(1) else { return 0 };
            b.times = next;
            return b.fonts.len();
        }
    }
    let short = std::fs::metadata(path).is_ok_and(|m| m.len() <= super::LARGEST_TABLE.into());
    let Some(bytes) = short.then(|| std::fs::read(path).ok()).flatten() else { return 0 };
    add(parse(bytes, path, flags & NOT_ENUM == 0), Some((path.to_path_buf(), flags))).map_or(0, |added| added.1)
}

/// 拿走 [`add_file`] 加的一遍；没照这个标志加过答假
pub fn remove_file(path: &Path, flags: u32) -> bool {
    remove(|b| b.is(path, flags))
}

fn remove(mine: impl Fn(&Batch) -> bool) -> bool {
    let mut own = OWN.write().unwrap_or_else(PoisonError::into_inner);
    let Some(k) = own.all.iter().position(mine) else { return false };
    own.all[k].times -= 1;
    if own.all[k].times == 0 {
        let gone = own.all.remove(k);
        gone.fonts.iter().for_each(|f| glyphs::forget(&f.1.glyphs));
        CHANGES.fetch_add(1, Ordering::Release);
    }
    true
}

impl Batch {
    fn is(&self, path: &Path, flags: u32) -> bool {
        self.file.as_ref().is_some_and(|(p, f)| p == path && *f == flags)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use base_nt::font::LogFont;
    use base_nt::outline::{Matrix, Step, GGO_NATIVE};

    use super::super::{choose, enumerate};
    use super::*;

    /// 自己用 fontTools 造的最小字体（和 `tools/nt-answers/w_memfont.h` 里的是同一份）：一个 em 1000 单位，A 是 800×700 的方块、宽 1000，B 宽 400
    const FONT: &[u8] = include_bytes!("kqone.ttf");
    /// 这几条测试都改同一张表，一条条来
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    fn named(name: &str) -> Vec<u8> {
        let wide = |s: &str| s.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<u8>>();
        let (old, new) = (wide("KQone"), wide(name));
        assert_eq!(old.len(), new.len());
        let mut out = FONT.to_vec();
        for i in 0..out.len() - old.len() {
            if out[i..].starts_with(&old) {
                out[i..i + old.len()].copy_from_slice(&new);
            }
        }
        out
    }

    /// 要这个名字：答的是谁、A 和 B 多宽
    fn asked(name: &str, weight: i32) -> (String, i32, i32) {
        let c = choose(&LogFont { height: -100, weight, ..LogFont::default() }.with_face(name)).unwrap();
        let laid = c.layout(&[0x41, 0x42], false);
        (c.name.clone(), laid[0].2, laid[1].2)
    }

    /// A 的轮廓
    fn square(c: &super::super::Chosen) -> Vec<Step> {
        c.main.shape(c.main.face.glyph(0x41), &Matrix::SAME, GGO_NATIVE).unwrap().steps
    }

    fn rows(name: &str) -> usize {
        enumerate(name, font::DEFAULT_CHARSET).len()
    }

    // Window/memfont_file_0：同一份文件加两次只列一份，第二次移除才让缓存作废。
    // 两条线程都已通过 add_file 的首次查找，读完同一份文件后一起登记。
    #[test]
    fn review_parallel_font() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let path = Path::new("parallel.ttf");
        let ready = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    let fonts = parse(FONT.to_vec(), path, true);
                    ready.wait();
                    assert!(add(fonts, Some((path.into(), 0))).is_some());
                });
            }
        });
        let added = changes();
        let count = || enumerable().iter().filter(|(_, f)| f.known.path == path).count();
        // Window/memfont_file_0：两条列举线程各取一份，卸载不应改掉已取到的名单。
        let held = std::thread::scope(|scope| {
            let reader = || enumerable().into_iter().filter(|(_, f)| f.known.path == path).collect::<Vec<_>>();
            let other = scope.spawn(reader);
            (reader(), other.join().ok())
        });
        let both = count();
        assert!(remove_file(path, 0));
        let once = (count(), changes());
        assert!(remove_file(path, 0));
        assert_eq!((both, once, count(), changes()), (1, (1, added), 0, added + 1));
        assert_eq!(held.0.len(), 1);
        assert!(held.1.is_some_and(|list| list.len() == 1 && list[0].0 == held.0[0].0));
    }

    // 在单独的测试进程里用仓库里的字体，既不用扫描系统字体，也不改别的测试的名单。
    fn isolated(test: &str) -> Result<bool, Box<dyn std::error::Error>> {
        const CHILD: &str = "KEAINIE_TEST_FONT_LIST_CHILD";
        if std::env::var(CHILD).as_deref() != Ok(test) {
            let status = std::process::Command::new(std::env::current_exe()?)
                .args(["--exact", test, "--nocapture"])
                .env(CHILD, test)
                .status()?;
            assert!(status.success());
            return Ok(false);
        }
        super::super::KNOWN.set(Vec::new()).map_err(|_| "字体已初始化")?;
        Ok(true)
    }

    // 据 OpenType maxp、Window/memfont_glyph。KQone 的字形号只有 0～3，
    // 改格式 4 的第二个 idDelta 让 A、B 各挪一格。逐字查、排字、列范围都只该剩空格和 A。
    #[test]
    fn ranges_and_layout_agree_on_missing_glyphs() -> Result<(), Box<dyn std::error::Error>> {
        if !isolated("fonts::own::tests::ranges_and_layout_agree_on_missing_glyphs")? {
            return Ok(());
        }
        let mut bytes = FONT.to_vec();
        let dir = font::directories(&mut |at, n| read(FONT, at, n));
        let (start, len) = dir.first().and_then(|d| d.find(b"cmap")).ok_or("少了 cmap")?;
        let table = &mut bytes[start as usize..][..len as usize];
        assert_eq!(&table[50..52], &(-63i16).to_be_bytes());
        table[50..52].copy_from_slice(&(-62i16).to_be_bytes());
        let lf = LogFont { height: -20, ..LogFont::default() }.with_face("KQone");
        for (data, b, count) in [(bytes, 0, 2), (FONT.to_vec(), 3, 3)] {
            let (id, _) = add_memory(data).ok_or("字体没装上")?;
            let chosen = choose(&lf).ok_or("选不到 KQone")?;
            let want = [24u32, 1, count, 2, 0x10020, ((count - 1) << 16) | 65].map(u32::to_le_bytes);
            assert_eq!(chosen.unicode_ranges(), want.as_flattened());
            assert_eq!(chosen.glyph_of(66), b);
            assert_eq!(chosen.layout(&[66], false)[0].1, b);
            assert!(remove_memory(id));
        }
        Ok(())
    }

    // 据 GetFontUnicodeRanges 和 glyphs/ranges.c：替身自带的字也列入，只接指定的部分。
    // 让图标字体只补一个码点，核对它没有把其余图标也带进来。
    #[test]
    fn ranges_include_only_the_selected_extra_glyph() -> Result<(), Box<dyn std::error::Error>> {
        use super::super::{choose_now, First, ICONS, ICONS_FAMILY};
        if !isolated("fonts::own::tests::ranges_include_only_the_selected_extra_glyph")? {
            return Ok(());
        }
        let (main, _) = add_memory(FONT.to_vec()).ok_or("缺 KQone")?;
        let (extra, _) = add_memory(ICONS.to_vec()).ok_or("缺图标")?;
        let lf = LogFont { height: -20, ..LogFont::default() }.with_face("KQone");
        let mut chosen = choose_now(&lf).ok_or("选不到 KQone")?;
        chosen.first = Some(First { family: ICONS_FAMILY, like: None, is: |c| c == 0xe001 });
        let glyph = chosen.glyph_of(0xe001);
        assert!(glyph > chosen.main.face.glyphs);
        let want = [28u32, u32::from(glyph <= 255), 4, 3, 0x10020, 0x20041, 0x1e001].map(u32::to_le_bytes);
        assert_eq!(chosen.unicode_ranges(), want.as_flattened());
        assert!(remove_memory(extra));
        assert!(remove_memory(main));
        Ok(())
    }

    // Window/memfont_file_0、fontlist_all：文件里的字体一起出现、一起消失。
    #[test]
    fn font_list_cold() -> Result<(), Box<dyn std::error::Error>> {
        if !isolated("fonts::own::tests::font_list_cold")? {
            return Ok(());
        }
        let path = Path::new("families.ttc");
        let install = || {
            let fonts = (0..96).flat_map(|i| parse(named(&format!("F{i:04}")), path, true)).collect();
            assert_eq!(add(fonts, Some((path.into(), 0))).map(|v| v.1), Some(96));
        };
        let list = || enumerate("", font::DEFAULT_CHARSET);
        install();
        let ready = std::sync::Barrier::new(4);
        let start = std::time::Instant::now();
        let lists = std::thread::scope(|s| {
            let readers = [(); 4].map(|_| {
                s.spawn(|| {
                    ready.wait();
                    list()
                })
            });
            readers.into_iter().filter_map(|t| t.join().ok()).collect::<Vec<_>>()
        });
        let elapsed = start.elapsed();
        let copies = lists.iter().map(Arc::as_ptr).collect::<std::collections::HashSet<_>>().len();
        eprintln!("四线程首列 {elapsed:?}，建了 {copies} 份");
        assert_eq!(lists.len(), 4);
        let complete = &lists[0];
        assert!(!complete.is_empty());
        assert!(remove_file(path, 0));
        assert!(list().is_empty());
        install();
        let first = enumerable().into_iter().next().ok_or("没装成字体")?.1;
        let during = std::thread::scope(|s| {
            let reader = s.spawn(list);
            while first.row.get().is_none() && !reader.is_finished() {
                std::thread::yield_now();
            }
            assert!(remove_file(path, 0));
            reader.join().ok()
        })
        .ok_or("列举失败")?;
        assert!(list().is_empty());
        assert_eq!(during.len(), complete.len());
        assert_eq!(copies, 1);
        Ok(())
    }

    /// Window/memfont_before、_add、_use、_twice、_remove、_after
    #[test]
    fn a_font_from_memory_is_found_by_name_until_it_is_removed() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let arial = asked("KQone", 400);
        assert_eq!(arial.0, "Arial");
        let everything = rows("");
        let (id, count) = add_memory(FONT.to_vec()).unwrap();
        assert_eq!((count, asked("kqone", 400)), (1, ("KQone".into(), 100, 40)));
        assert_eq!((rows("KQone"), rows("")), (0, everything), "列不出来");
        let (again, _) = add_memory(FONT.to_vec()).unwrap();
        assert!(id != again && remove_memory(id));
        assert_eq!(asked("KQone", 400).1, 100, "还有一份");
        assert!(!remove_memory(id) && !remove_memory(0) && remove_memory(again));
        assert_eq!(asked("KQone", 400), arial);
    }

    /// Window/memfont_arial：和装好的重名，一样合适的用自己的，要粗的还是装好的那个粗的。
    /// 不拿 Arial 试：装上以后整个进程都看得见，同时在跑的别的测试要 Arial 会拿到这一份（字形那条就这样错过一回）
    #[test]
    fn an_own_font_beats_the_installed_one_of_the_same_name() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (before, bold, all) = (asked("Menlo", 400), asked("Menlo", 700), rows("Menlo"));
        let instead = asked("KQnon", 400);
        let (id, _) = add_memory(named("Menlo")).unwrap();
        assert_eq!(asked("Menlo", 400), ("Menlo".into(), 100, 40));
        assert_eq!((asked("Menlo", 700), rows("Menlo")), (bold, all));
        assert_eq!(asked("KQnon", 400), instead, "没有的字体用装好的顶");
        // 字形也是自己那份的，不是 Mac 装好的同名字体的：一整块方的
        let c = choose(&LogFont { height: -100, weight: 400, ..LogFont::default() }.with_face("Menlo")).unwrap();
        let steps = square(&c);
        let ends = |s: &Step| match *s {
            Step::Move(p) | Step::Line(p) | Step::Quad(_, p) | Step::Bend(_, p) | Step::Cubic(_, _, p) => {
                (p.x.round(), p.y.round())
            }
        };
        let (mut xs, mut ys): (Vec<f64>, Vec<f64>) = steps.iter().map(ends).unzip();
        xs.sort_by(f64::total_cmp);
        ys.sort_by(f64::total_cmp);
        assert_eq!((xs[0], xs[xs.len() - 1], ys[0], ys[ys.len() - 1]), (10.0, 90.0, 0.0, 70.0));
        assert!(remove_memory(id));
        assert_eq!(asked("Menlo", 400), before);
    }

    /// Window/memfont_bad_*、_ttc
    #[test]
    fn broken_fonts_are_refused_and_collections_count_every_font() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        for bad in [vec![0; 728], vec![b'x'; 728], FONT[..364].to_vec(), FONT[..720].to_vec(), Vec::new()] {
            assert!(add_memory(bad).is_none());
        }
        let mut both = b"ttcf\0\x01\0\0\0\0\0\x02".to_vec();
        let starts = [20u32, 20 + FONT.len() as u32];
        starts.iter().for_each(|at| both.extend(at.to_be_bytes()));
        for (start, name) in starts.iter().zip(["KQone", "KQtwo"]) {
            let mut one = named(name);
            for t in 0..usize::from(one[5]) {
                let at = 12 + 16 * t + 8;
                let moved = u32::from_be_bytes(one[at..at + 4].try_into().unwrap()) + start;
                one[at..at + 4].copy_from_slice(&moved.to_be_bytes());
            }
            both.extend(one);
        }
        let (id, count) = add_memory(both).unwrap();
        assert_eq!((count, asked("KQone", 400).1, asked("KQtwo", 400).0), (2, 100, "KQtwo".into()));
        let c = choose(&LogFont { height: -100, weight: 400, ..LogFont::default() }.with_face("KQtwo")).unwrap();
        assert!(!square(&c).is_empty());
        assert!(remove_memory(id));
        assert_eq!(asked("KQtwo", 400).0, "Arial");
    }

    /// Window/memfont_file_10、_30、_busy、_missing
    #[test]
    fn a_font_file_is_counted_per_flags() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let path = std::env::temp_dir().join(format!("base-own-font-{}.ttf", std::process::id()));
        assert_eq!(add_file(&path, PRIVATE), 0);
        for flags in [0, PRIVATE, NOT_ENUM, PRIVATE | NOT_ENUM] {
            std::fs::write(&path, named("KQtwo")).unwrap();
            let everything = rows("");
            let old = super::super::family_list("").len();
            assert_eq!((add_file(&path, flags), add_file(&path, flags)), (1, 1));
            assert_eq!(super::super::family_list("").len() > old, flags & NOT_ENUM == 0);
            assert_eq!((rows("KQtwo") > 0, rows("") > everything), (flags & NOT_ENUM == 0, flags & NOT_ENUM == 0));
            assert!(!remove_file(&path, flags ^ PRIVATE), "标志不一样的拿不走");
            // 文件没了照样用
            std::fs::remove_file(&path).unwrap();
            assert!(remove_file(&path, flags));
            assert_eq!(asked("KQtwo", 400), ("KQtwo".into(), 100, 40), "加了两遍");
            assert!(remove_file(&path, flags));
            assert_eq!((asked("KQtwo", 400).0, remove_file(&path, flags)), ("Arial".into(), false));
            assert_eq!(super::super::family_list("").len(), old);
            assert_eq!(rows(""), everything);
        }
    }
}
