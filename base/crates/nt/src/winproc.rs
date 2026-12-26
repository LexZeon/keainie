// SPDX-License-Identifier: MIT
//! 窗口过程收哪一版的字：ANSI 的（A 版）还是 UTF-16 的（W 版）（文档「Conventions for Function Prototypes」「CallWindowProcW」）。
//!
//! 每个过程记着它收哪一版，消息是另一版的由 user32 换。规矩两条：
//! - 系统自带的控件只跑 W 版的那一个过程。问类、问窗口时，A 版的函数答 A 版的地址（真 Windows 也这样，ansiproc.c 的 `Class/*`），
//!   拿它当函数直接叫的老程序也对；可是把自带的地址交回来时，不管是哪一版的、交给哪个函数，都当成收 W 版的那个，
//!   装和拆用的不是同一版也就不会错。交给 CallWindowProc 的字是哪一版照地址认，不照叫的函数：真 Windows 上这种地址直接叫、不换字，
//!   程序照 IsWindowUnicode 挑 CallWindowProcA 还是 W，外面又压了一层另一版的时候会挑错，字却一直是当初问来的那一版（ansilayer.c 的 `Lay/*`）。
//! - 程序自己的过程，用哪一版的函数装的就收哪一版的。用另一版的函数问，答一个句柄（文档「GetWindowLongPtrW」「WNDCLASSEXW」：
//!   答的可能是只有 CallWindowProc 认的句柄），里面记着地址和版本：少了它，A 版的程序包一层公共控件（W 版的类）时，
//!   A 版的字会直接交给 W 版的过程，读写都到界外。
//!
//! IsWindowUnicode（文档：窗口是不是 Unicode 的）照现在的过程答：程序自己的照它收哪一版，程序照这个挑 CallWindowProcA 还是 W，
//! 答得不一样，A 版的缓冲就当成 W 版的写了。自带的控件明明只收 W 版的，答的是真 Windows 会答的那版（ansiproc.c 的 `Kind/*`）：
//! 反正两版的函数对它都行，老程序照它定自己这边用哪一版。
//!
//! 对话框的过程例外，两版的地址各是各的：文档「DefDlgProcA」「DefDlgProcW」是导出的函数，程序拿它登记自己的对话框类，
//! 它又把消息原样转给程序的对话框过程，字得是那一版的。窗口原来是哪一个，交回来就还是哪一个。

use std::sync::{Mutex, OnceLock, PoisonError};

use crate::class::BUILTINS;
use crate::window::Window;

/// 过程的地址、收不收 A 版的字
pub type Procedure = (u64, bool);

/// 自带的一个类的两个过程
#[derive(Clone, Copy)]
struct Pair {
    ansi: u64,
    wide: u64,
    dialog: bool,
    /// 真 Windows 里两版不是同一个过程的（编辑框、滚动条）：另一版来问给的是句柄，拿它装回去是刚建时的那版
    /// （ansiproc.c 的 `Kind/Sub/Edit_*`，ansitext.c 的 `Kind/Mixed/ScrollBar_*`）
    keeps: bool,
    /// 滚动条就算用 A 版的函数建也是 W 版的（ansiproc.c 的 `Kind/Class/ScrollBar_made_A`）
    always_wide: bool,
}

/// 自带的各对。地址都在借来的 ntdll 里那两张表上，挨在一起：`low`～`high` 以外的一看就不是，程序自己的过程不用一对一对找
struct Pairs {
    list: Vec<Pair>,
    low: u64,
    high: u64,
}

/// 一个进程的窗口过程
#[derive(Default)]
pub struct Procedures {
    pairs: OnceLock<Pairs>,
    /// 给过的句柄，第几个就是句柄的低 16 位。一样的只给一个，不收回（真 Windows 也不收）
    handles: Mutex<Vec<Procedure>>,
}

/// 系统自己的对话框类的原子（文档「About Window Classes」：#32770）
const DIALOG_ATOM: u16 = 0x8002;

/// 句柄的高 16 位（真 Windows 的 ansiproc.c `Own/*`）：程序的地址到不了这里
const HANDLE: u64 = 0xffff;

/// 是句柄的答第几个
fn index(value: u64) -> Option<usize> {
    (value >> 16 == HANDLE).then_some((value & 0xffff) as usize)
}

impl Procedures {
    /// 自带的类的过程：A 版、W 版两张表（[`crate::class::Builtin::procedure`] 是第几格）。一个进程只记一次
    pub fn set_builtin(&self, ansi: &[u64], wide: &[u64]) {
        let pair = |builtin: &crate::class::Builtin| {
            let (ansi, wide) = (*ansi.get(builtin.procedure)?, *wide.get(builtin.procedure)?);
            let is = |name: &str| builtin.name.eq_ignore_ascii_case(name);
            let (dialog, always_wide) = (is("#32770"), is("ScrollBar"));
            let keeps = always_wide || is("Edit");
            (ansi != 0 && wide != 0 && ansi != wide).then_some(Pair { ansi, wide, dialog, keeps, always_wide })
        };
        let list: Vec<Pair> = BUILTINS.iter().filter_map(pair).collect();
        let all = || list.iter().flat_map(|p| [p.ansi, p.wide]);
        let (low, high) = (all().min().unwrap_or(u64::MAX), all().max().unwrap_or(0));
        let _ = self.pairs.set(Pairs { list, low, high });
    }

    /// 哪一对里有这个地址（不管是哪一版的）
    fn pair(&self, address: u64) -> Option<Pair> {
        let pairs = self.pairs.get()?;
        if address < pairs.low || address > pairs.high {
            return None;
        }
        pairs.list.iter().find(|p| address == p.ansi || address == p.wide).copied()
    }

    /// 程序交回来的过程，用 A 版还是 W 版的函数交的：真去叫哪个地址、它收哪一版的字
    pub fn given(&self, value: u64, ansi: bool) -> Procedure {
        if let Some(i) = index(value) {
            let known = self.handles.lock().unwrap_or_else(PoisonError::into_inner).get(i).copied();
            return known.unwrap_or((value, ansi));
        }
        match self.pair(value) {
            Some(pair) if pair.dialog => (value, value == pair.ansi),
            Some(pair) => (pair.wide, false),
            None => (value, ansi),
        }
    }

    /// 程序拿一个过程叫 CallWindowProcA 还是 W：真去叫哪个地址、它收哪一版的字，和程序给的字是不是 A 版的。
    /// 自带的（对话框的除外，它两版各是各的）照地址认，别的照叫的函数
    pub fn called(&self, value: u64, ansi: bool) -> (Procedure, bool) {
        match self.pair(value) {
            Some(pair) if !pair.dialog => ((pair.wide, false), value == pair.ansi),
            _ => (self.given(value, ansi), ansi),
        }
    }

    /// 用 A 版还是 W 版的函数问一个类的过程，答什么。`class`：登记时给的，和用的是不是 A 版的函数
    pub fn of_class(&self, class: Procedure, ansi: bool) -> u64 {
        match self.pair(class.0) {
            Some(pair) if ansi => pair.ansi,
            Some(pair) => pair.wide,
            None => self.shown(self.given(class.0, class.1), ansi),
        }
    }

    /// 用 A 版还是 W 版的函数问一扇窗口的过程，答什么。对话框的只有系统自己的那个类、用 A 版的函数建的、用 A 版问，才答 A 版的地址：
    /// 别的对话框过程收不得 A 版的字（ansidlg.c 的 `Dialog/W`，ansinote.c 的 `Dlg/*W_A_a`）
    pub fn of_window(&self, w: &Window, ansi: bool) -> u64 {
        match self.pair(w.procedure) {
            Some(pair) if ansi && (!pair.dialog || (w.class == DIALOG_ATOM && w.made_ansi)) => pair.ansi,
            Some(_) => w.procedure,
            None => self.shown((w.procedure, w.takes_ansi), ansi),
        }
    }

    fn shown(&self, procedure: Procedure, ansi: bool) -> u64 {
        if procedure.1 == ansi || procedure.0 == 0 {
            return procedure.0;
        }
        let mut handles = self.handles.lock().unwrap_or_else(PoisonError::into_inner);
        let at = handles.iter().position(|&known| known == procedure).unwrap_or_else(|| {
            handles.push(procedure);
            handles.len() - 1
        });
        if at > 0xffff {
            // 65536 个都给完了：照原样答地址
            handles.truncate(0x1_0000);
            return procedure.0;
        }
        HANDLE << 16 | at as u64
    }

    /// 刚建的窗口用类的过程。`class`：登记时给的，和用的是不是 A 版的函数；`system`：是系统登记的类，不是程序的
    pub fn start(&self, w: &mut Window, class: Procedure, system: bool) {
        w.first = self.given(class.0, class.1);
        (w.procedure, w.takes_ansi) = w.first;
        // 系统的类两版都有，照建窗口的函数；程序拿自带的过程登记的类照登记的函数（ansiproc.c 的 `Kind/Class/*`、`Kind/Super/*`）
        let pair = self.pair(w.procedure);
        w.shown_ansi = match pair {
            Some(pair) => !pair.always_wide && (class.1 || system && w.made_ansi),
            None => w.takes_ansi,
        };
        // 程序照自带的登记的类也只有登记的那一版，另一版来问给的是句柄（ansinote.c 的 `Kind/Ctl/*`、`Kind/Dlg/*`）
        w.keeps_shown = pair.filter(|p| p.keeps || !system).map(|_| w.shown_ansi);
    }

    /// 用 A 版还是 W 版的函数给窗口换过程，答原来的。自带的那一对里哪个地址交回来，都是窗口原来那个
    pub fn install(&self, w: &mut Window, value: u64, ansi: bool) -> u64 {
        let before = self.of_window(w, ansi);
        let own = self.pair(w.first.0).filter(|p| value == p.ansi || value == p.wide);
        (w.procedure, w.takes_ansi) = if own.is_some() { w.first } else { self.given(value, ansi) };
        w.shown_ansi = match own {
            // 程序自己的对话框类两版来问给的都是同一个地址，看不出谁问的：总回刚建时的
            Some(pair) => w.keeps_shown.filter(|&first| pair.dialog || (value == pair.ansi) != first).unwrap_or(ansi),
            None if self.pair(w.procedure).is_some() => ansi,
            None => w.takes_ansi,
        };
        before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EDIT: u64 = 11;
    const DIALOG: u64 = 10;
    const MINE: u64 = 0x7ff0_1234;
    /// 自带的类两版各一个：A 表是 0x100 起，W 表是 0x200 起
    fn procedures() -> Procedures {
        let made = Procedures::default();
        let table = |from: u64| (0..17).map(|i| from + i).collect::<Vec<u64>>();
        made.set_builtin(&table(0x100), &table(0x200));
        made
    }
    fn window(p: &Procedures, class: Procedure, made_ansi: bool) -> Window {
        let mut w = Window { made_ansi, class: 0xc000, ..Window::default() };
        p.start(&mut w, class, false);
        w
    }
    /// 系统的类（过程第几格）用 A 版还是 W 版的函数建一扇
    fn system(p: &Procedures, slot: u64, made_ansi: bool) -> Window {
        let mut w = Window { made_ansi, ..Window::default() };
        p.start(&mut w, (0x200 + slot, false), true);
        w
    }
    fn now(w: &Window) -> Procedure {
        (w.procedure, w.takes_ansi)
    }

    /// 自带的控件：问哪一版答哪一版的地址，交回来的不管哪一版都是收 W 版的那个
    #[test]
    fn builtin_controls_only_run_the_wide_procedure() {
        let p = procedures();
        for class in [0, 7, EDIT] {
            let (ansi, wide) = (0x100 + class, 0x200 + class);
            for registered in [(wide, false), (ansi, true), (ansi, false), (wide, true)] {
                assert_eq!((p.of_class(registered, true), p.of_class(registered, false)), (ansi, wide));
                for made in [true, false] {
                    let mut w = window(&p, registered, made);
                    assert_eq!(now(&w), (wide, false));
                    assert_eq!((p.of_window(&w, true), p.of_window(&w, false)), (ansi, wide));
                    // 一版装、另一版拆
                    for (install, remove) in [(true, true), (true, false), (false, true), (false, false)] {
                        let old = p.install(&mut w, MINE, install);
                        assert_eq!((old, now(&w)), (if install { ansi } else { wide }, (MINE, install)));
                        p.install(&mut w, old, remove);
                        assert_eq!(now(&w), (wide, false));
                    }
                }
            }
            for value in [ansi, wide] {
                for function in [true, false] {
                    assert_eq!(p.given(value, function), (wide, false));
                    // CallWindowProc 的字照地址认，不照叫的函数
                    assert_eq!(p.called(value, function), ((wide, false), value == ansi));
                }
            }
        }
    }

    /// 程序自己的过程用另一版问答句柄，换回来还是原来的；一样的只给一个
    #[test]
    fn other_procedures_are_handles_for_the_other_version() {
        let p = procedures();
        let mut w = window(&p, (MINE, false), true);
        let handle = p.of_window(&w, true);
        assert_eq!((handle >> 16, p.of_window(&w, false)), (0xffff, MINE));
        assert_eq!((p.of_class((MINE, false), true), p.of_class((MINE, false), false)), (handle, MINE));
        assert_ne!(p.of_class((MINE, true), false), handle);
        assert_eq!((p.given(handle, true), p.given(handle, false)), ((MINE, false), (MINE, false)));
        for function in [true, false] {
            assert_eq!(p.called(handle, function), ((MINE, false), function));
            assert_eq!(p.called(MINE, function), ((MINE, function), function));
        }
        // 拿句柄登记的类照句柄里记的
        assert_eq!(now(&window(&p, (handle, true), true)), (MINE, false));
        assert_eq!((p.install(&mut w, 0x5555, true), now(&w)), (handle, (0x5555, true)));
        assert_eq!((p.install(&mut w, handle, true), now(&w)), (0x5555, (MINE, false)));
        // 没给过的句柄、没有过程的，照原样
        assert_eq!(p.given(0xffff_7777, true), (0xffff_7777, true));
        assert_eq!(p.of_class((0, false), true), 0);
    }

    /// 对话框的两个地址各是各的；交回来的是窗口原来那个
    #[test]
    fn dialog_procedures_keep_their_version() {
        let p = procedures();
        let (ansi, wide) = (0x100 + DIALOG, 0x200 + DIALOG);
        assert_eq!((p.of_class((wide, false), true), p.of_class((wide, false), false)), (ansi, wide));
        for function in [true, false] {
            assert_eq!((p.given(ansi, function), p.given(wide, function)), ((ansi, true), (wide, false)));
            assert_eq!(p.called(ansi, function), ((ansi, true), function));
            assert_eq!(p.called(wide, function), ((wide, false), function));
        }
        // 类的原子、类、用 A 版的函数建的、原来哪一个、用 A 版问答什么
        for (atom, class, made, first, asked) in [
            (DIALOG_ATOM, (wide, false), true, (wide, false), ansi),
            (DIALOG_ATOM, (wide, false), false, (wide, false), wide),
            (0xc000, (wide, false), true, (wide, false), wide),
            (0xc000, (ansi, true), true, (ansi, true), ansi),
        ] {
            let mut w = Window { class: atom, ..window(&p, class, made) };
            assert_eq!((now(&w), p.of_window(&w, true), p.of_window(&w, false)), (first, asked, first.0));
            for value in [ansi, wide] {
                for function in [true, false] {
                    p.install(&mut w, MINE, function);
                    assert_eq!((p.install(&mut w, value, function), now(&w)), (MINE, first));
                }
            }
        }
    }

    /// IsWindowUnicode：装着程序自己的过程时照它收哪一版；自带的照真 Windows 的 `Kind/*`
    #[test]
    fn is_window_unicode_follows_the_procedure() {
        let p = procedures();
        let slot = |name: &str| BUILTINS.iter().find(|b| b.name.eq_ignore_ascii_case(name)).unwrap().procedure as u64;
        assert_eq!((slot("Edit"), slot("#32770")), (EDIT, DIALOG));
        // 名字、建、装、拆用的是不是 A 版：刚建好、装着、拆了答的是不是「不是」
        for (name, [made, install, remove], [first, on, off]) in [
            ("Button", [true, true, true], [true, true, true]),
            ("Button", [true, false, false], [true, false, false]),
            ("Button", [false, true, true], [false, true, true]),
            ("Button", [false, false, true], [false, false, true]),
            ("#32770", [true, false, false], [true, false, false]),
            ("#32770", [false, true, true], [false, true, true]),
            // 两版不是同一个的：另一版问来的装回去还是刚建时的，照原样的地址才看用哪版的函数装
            ("Edit", [true, false, false], [true, false, true]),
            ("Edit", [false, true, true], [false, true, false]),
            ("Edit", [false, false, true], [false, false, true]),
            ("Edit", [true, true, false], [true, true, false]),
            ("ScrollBar", [true, true, true], [false, true, false]),
            ("ScrollBar", [true, false, true], [false, false, true]),
        ] {
            let mut w = system(&p, slot(name), made);
            assert_eq!(w.shown_ansi, first, "{name}");
            let old = p.install(&mut w, MINE, install);
            assert_eq!((w.shown_ansi, w.takes_ansi), (on, install), "{name}");
            p.install(&mut w, old, remove);
            assert_eq!(w.shown_ansi, off, "{name} {made} {install} {remove}");
        }
        // 程序拿自带的过程登记的类照登记的函数，不看用哪版建
        for made in [true, false] {
            assert!(window(&p, (0x200 + EDIT, true), made).shown_ansi);
            assert!(!window(&p, (0x100 + EDIT, false), made).shown_ansi);
            assert!(window(&p, (MINE, true), made).shown_ansi && !window(&p, (MINE, false), made).shown_ansi);
        }
        // 这种类也只有登记的那一版
        let mut w = window(&p, (0x200 + slot("Button"), true), true);
        let old = p.install(&mut w, MINE, false);
        p.install(&mut w, old, false);
        assert!(w.shown_ansi);
        let mut w = window(&p, (0x100 + DIALOG, true), true);
        let old = p.install(&mut w, MINE, false);
        p.install(&mut w, old, false);
        assert!(w.shown_ansi);
        // 自己的窗口装上自带的过程，照装的函数
        let mut w = window(&p, (MINE, false), false);
        p.install(&mut w, 0x100, true);
        assert!(w.shown_ansi && !w.takes_ansi);
    }

    /// 句柄给完了答地址，给过的还认得
    #[test]
    fn handles_run_out() {
        let p = procedures();
        for i in 1..=0x1_0000 {
            p.handles.lock().unwrap().push((i << 8, false));
        }
        assert_eq!(p.of_class((0x5555, false), true), 0x5555);
        assert_eq!(p.of_class((0x1_0000 << 8, false), true), 0xffff_ffff);
        assert_eq!(p.given(0xffff_ffff, true), (0x1_0000 << 8, false));
    }
}
