// SPDX-License-Identifier: MIT
//! 窗口过程收哪一版的字：ANSI 的（A 版）还是 UTF-16 的（W 版）（文档「Conventions for Function Prototypes」「CallWindowProcW」）。
//!
//! 真 Windows 的规矩（tools/nt-answers/procways.c 把程序套子类的走法全问了一遍）：
//! - 窗口、类记着两样：交进来的地址，和哪一版（窗口的就是 IsWindowUnicode 答的那一版）。同一版的函数来问给地址，另一版来问给句柄，
//!   里面记着那两样（文档「GetWindowLongPtrW」「WNDCLASSEXW」：答的可能是只有 CallWindowProc 认的句柄）。
//! - 系统的类两版都有：按钮、列表框、对话框这些，两版来问各给各的地址；编辑框只有建窗口的那一版，A 版建的滚动条只有 W 版，
//!   另一版来问也是句柄。
//!   问系统的类（GetClassInfo、GetClassLongPtr）总给地址。程序照问来的过程自己登记的类只有登记的那一版。
//! - 拿自带的地址叫 CallWindowProcA、W，直接叫、不换字：字是哪一版照地址认，不照叫的函数。拿句柄叫的、叫程序自己的过程的，照叫的函数。
//!   两样得配着做：该给句柄的地方给了地址，程序用一版问、用另一版叫，字就全错，还会写出缓冲。
//!
//! 底座不一样的只有一处：自带的控件只跑 W 版的那一个过程，交回来的不管是哪一版的地址、哪一版的句柄，真去叫的都是它，字由 user32 换。
//! 装和拆用的不是同一版也就不会错。
//!
//! 对话框的过程例外，两版的地址各是各的：文档「DefDlgProcA」「DefDlgProcW」是导出的函数，程序拿它登记自己的对话框类，
//! 它又把消息原样转给程序的对话框过程，字得是那一版的。程序自己登记的类照登记的地址；系统对话框照建、换、叫的版本（ansidlg.c）。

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
    /// 编辑框：系统的类的窗口也只有建的那一版
    edit: bool,
    /// 滚动条：用 A 版的函数建的只有 W 版（ansiproc.c 的 `Kind/Class/ScrollBar_made_A`）
    scroll: bool,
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
            let (dialog, edit, scroll) = (is("#32770"), is("Edit"), is("ScrollBar"));
            (ansi != 0 && wide != 0 && ansi != wide).then_some(Pair { ansi, wide, dialog, edit, scroll })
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

    /// 程序交来的值是哪个地址、哪一版：句柄里记着，地址的照交它的函数
    fn read(&self, value: u64, ansi: bool) -> Procedure {
        let known = |i| self.handles.lock().unwrap_or_else(PoisonError::into_inner).get(i).copied();
        index(value).and_then(known).unwrap_or((value, ansi))
    }

    /// 真去叫哪个地址、它收哪一版的字
    fn runs(&self, (address, ansi): Procedure) -> Procedure {
        match self.pair(address) {
            Some(pair) if pair.dialog => (address, address == pair.ansi),
            Some(pair) => (pair.wide, false),
            None => (address, ansi),
        }
    }

    /// 登记类时交来的（值、用的是不是 A 版的函数）是哪个地址、哪一版。拿自带的过程的句柄登记，算登记的那一版；
    /// 程序自己的过程照句柄里记的（真 Windows 也算登记的那一版，那样字就错了，ansiproc.c 的 `Super/OwnA_WW_*`）
    fn registered(&self, class: Procedure) -> Procedure {
        let (address, ansi) = self.read(class.0, class.1);
        (address, if self.pair(address).is_some() { class.1 } else { ansi })
    }

    /// 程序拿一个过程叫 CallWindowProcA 还是 W：真去叫哪个地址、它收哪一版的字，和程序给的字是不是 A 版的。`first`：单一版本的类原来的过程。
    /// 真机 ansidlg.c 的 Back/*：系统对话框两版都能叫，子类转交哪一版的地址就收哪一版的字
    pub fn called(&self, value: u64, ansi: bool, first: impl FnOnce() -> Option<Procedure>) -> (Procedure, bool) {
        let Some(pair) = self.pair(value) else {
            return (self.runs(self.read(value, ansi)), ansi);
        };
        let text = value == pair.ansi;
        let own = |f: &Procedure| f.0 == pair.ansi || f.0 == pair.wide;
        let runs = if pair.dialog { first().filter(own).unwrap_or((value, text)) } else { (pair.wide, false) };
        (runs, text)
    }

    /// 用 A 版还是 W 版的函数问一个类的过程，答什么。`class`：登记时给的，和用的是不是 A 版的函数；`system`：是系统登记的类，不是程序的
    pub fn of_class(&self, class: Procedure, system: bool, ansi: bool) -> u64 {
        let registered = self.registered(class);
        match self.pair(registered.0).filter(|_| system) {
            Some(pair) if ansi => pair.ansi,
            Some(pair) => pair.wide,
            None => self.shown(registered, ansi),
        }
    }

    /// GetWindowLong 问一扇窗口的过程，答什么。`narrow`：32 位的程序
    pub fn asked(&self, w: &Window, ansi: bool, narrow: bool) -> u64 {
        // 32 位的程序里，A 版建的滚动条没换过过程时两版来问都给地址，换过程（[`Procedures::install`]）答的还是句柄；
        // 程序拿它的过程自己登记的类不算（真 Windows 的 32 位 procways.c `ScrollBar/A_GetA`、`ScrollBar/A_SetA`、`ScrollBar.L_WW/A_GetA`）
        match self.pair(w.procedure).filter(|_| narrow && w.scroll_ansi && w.procedure == w.first.0) {
            Some(pair) if ansi => pair.ansi,
            _ => self.of_window(w, ansi),
        }
    }

    /// 用 A 版还是 W 版的函数给窗口换过程时，答原来的是什么
    pub fn of_window(&self, w: &Window, ansi: bool) -> u64 {
        match self.pair(w.procedure).filter(|p| w.both_versions && (w.first.0 == p.ansi || w.first.0 == p.wide)) {
            None => self.shown((w.address, w.shown_ansi), ansi),
            Some(pair) if ansi => pair.ansi,
            Some(pair) => pair.wide,
        }
    }

    /// 真 Windows twoparam.c 的 change、restore。Wine user32/win.c 的 set_dialog_proc
    /// 存句柄，get_window_long_ptr 在找不到对应版本时原样交回句柄；winproc.c 再问另一版。
    pub fn save_dialog(&self, value: u64, ansi: bool) -> u64 {
        let given = self.read(value, ansi);
        self.shown(given, !given.1)
    }

    pub fn dialog(&self, value: u64, ansi: bool) -> u64 {
        let (address, version) = self.read(value, ansi);
        if ansi == version {
            address
        } else {
            0
        }
    }

    /// 同一版来问给地址，另一版来问给句柄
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

    /// 刚建的窗口用类的过程。`class`、`system` 和 [`Procedures::of_class`] 的一样
    pub fn start(&self, w: &mut Window, class: Procedure, system: bool) {
        let registered = self.registered(class);
        w.first = self.runs(registered);
        (w.procedure, w.takes_ansi) = w.first;
        (w.address, w.shown_ansi) = registered;
        w.both_versions = false;
        if let Some(pair) = self.pair(registered.0).filter(|_| system) {
            // 系统的类照建窗口的函数
            w.scroll_ansi = pair.scroll && w.made_ansi;
            w.both_versions = !pair.edit && !w.scroll_ansi;
            w.shown_ansi = !pair.scroll && (class.1 || w.made_ansi);
            w.address = if w.shown_ansi { pair.ansi } else { pair.wide };
            // 真机 ansidlg.c 的 Kind/Dialog、procways.c 的 DlgProc：系统对话框按建窗的版本转交。
            if pair.dialog {
                w.first = (w.address, w.shown_ansi);
                (w.procedure, w.takes_ansi) = w.first;
            }
        }
    }

    /// 用 A 版还是 W 版的函数给窗口换过程，答原来的
    pub fn install(&self, w: &mut Window, value: u64, ansi: bool) -> u64 {
        let before = self.of_window(w, ansi);
        let given = self.read(value, ansi);
        let own = self.pair(w.first.0).filter(|p| given.0 == p.ansi || given.0 == p.wide);
        (w.procedure, w.takes_ansi) = match own {
            // 真机 ansidlg.c 的 Back/*「拆了」：还原系统对话框时，按最后一次装的函数转交。
            Some(p) if p.dialog && w.both_versions => (if ansi { p.ansi } else { p.wide }, ansi),
            Some(_) => w.first,
            None => self.runs(given),
        };
        (w.address, w.shown_ansi) = (given.0, if own.is_some() && w.both_versions { ansi } else { given.1 });
        before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EDIT: u64 = 11;
    const DIALOG: u64 = 10;
    const SCROLL: u64 = 0;
    const BUTTON: u64 = 7;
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

    /// 是句柄
    fn handle(value: u64) -> bool {
        value >> 16 == 0xffff
    }

    /// 自带的控件：交回来的不管哪一版、是地址还是句柄，都是收 W 版的那个；叫 CallWindowProc 时地址照地址认字，句柄照叫的函数
    #[test]
    fn builtin_controls_only_run_the_wide_procedure() {
        let p = procedures();
        for class in [SCROLL, BUTTON, EDIT] {
            let (ansi, wide) = (0x100 + class, 0x200 + class);
            let mut windows: Vec<Window> = [true, false].map(|made| system(&p, class, made)).into();
            for registered in [(wide, false), (ansi, true), (ansi, false), (wide, true)] {
                windows.extend([true, false].map(|made| window(&p, registered, made)));
            }
            for made in windows {
                assert_eq!(now(&made), (wide, false));
                for (install, remove) in [(true, true), (true, false), (false, true), (false, false)] {
                    let mut w = made.clone();
                    let old = p.install(&mut w, MINE, install);
                    assert_eq!((now(&w), p.of_window(&w, install)), ((MINE, install), MINE));
                    // 程序拿它叫
                    for function in [true, false] {
                        let text = if handle(old) { function } else { old == ansi };
                        assert_eq!(p.called(old, function, || None), ((wide, false), text));
                    }
                    p.install(&mut w, old, remove);
                    assert_eq!(now(&w), (wide, false));
                    // 句柄装回去还是原来那一版，地址照装的函数
                    assert_eq!(w.shown_ansi, if handle(old) { made.shown_ansi } else { remove });
                }
            }
            for value in [ansi, wide] {
                for function in [true, false] {
                    assert_eq!(p.called(value, function, || None), ((wide, false), value == ansi));
                }
            }
        }
    }

    /// 问自带的过程：系统的类两版都给地址，编辑框、滚动条的窗口和程序自己登记的类另一版来问给句柄
    #[test]
    fn asking_the_other_version_of_a_builtin() {
        let p = procedures();
        let is = |value: u64, address: Option<u64>| address.map_or(handle(value), |a| value == a);
        // 过程第几格、用不用 A 版建、A 版和 W 版各问到什么（None 是句柄）
        for (slot, made, ansi, wide) in [
            (BUTTON, true, Some(0x100 + BUTTON), Some(0x200 + BUTTON)),
            (BUTTON, false, Some(0x100 + BUTTON), Some(0x200 + BUTTON)),
            (EDIT, true, Some(0x100 + EDIT), None),
            (EDIT, false, None, Some(0x200 + EDIT)),
            (SCROLL, true, None, Some(0x200 + SCROLL)),
            (SCROLL, false, Some(0x100 + SCROLL), Some(0x200 + SCROLL)),
            (DIALOG, true, Some(0x100 + DIALOG), Some(0x200 + DIALOG)),
            (DIALOG, false, Some(0x100 + DIALOG), Some(0x200 + DIALOG)),
        ] {
            let w = system(&p, slot, made);
            assert!(is(p.of_window(&w, true), ansi) && is(p.of_window(&w, false), wide), "{slot} {made}");
            // 32 位的程序只有刚建的滚动条不一样：两版来问都给地址，换过程答的还是句柄
            let asked = |ansi, narrow| p.asked(&w, ansi, narrow);
            let narrow_ansi = if slot == SCROLL { Some(0x100 + SCROLL) } else { ansi };
            assert!(is(asked(true, true), narrow_ansi) && is(asked(false, true), wide), "{slot} {made}");
            assert_eq!([true, false].map(|a| asked(a, false)), [true, false].map(|a| p.of_window(&w, a)));
            let mut used = w.clone();
            assert!(is(p.install(&mut used, MINE, true), ansi));
            assert_eq!(p.asked(&used, true, true), MINE);
            let class = (0x200 + slot, false);
            assert_eq!((p.of_class(class, true, true), p.of_class(class, true, false)), (0x100 + slot, 0x200 + slot));
        }
        // 自己登记的类，32 位的也只有登记的那一版
        let w = window(&p, (0x200 + SCROLL, false), true);
        assert!(handle(p.asked(&w, true, true)) && p.asked(&w, false, true) == 0x200 + SCROLL);
        for slot in [BUTTON, EDIT, DIALOG] {
            for address in [0x100 + slot, 0x200 + slot] {
                for version in [true, false] {
                    let w = window(&p, (address, version), true);
                    let other = p.of_class((address, version), false, !version);
                    assert_eq!((p.of_class((address, version), false, version), handle(other)), (address, true));
                    assert_eq!((p.of_window(&w, version), p.of_window(&w, !version)), (address, other));
                    // 照问来的再登记一层：句柄也算登记的那一版
                    assert_eq!(p.of_class((other, !version), false, !version), address);
                    assert!(handle(p.of_class((other, !version), false, version)));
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
        assert_eq!((p.of_class((MINE, false), false, true), p.of_class((MINE, false), false, false)), (handle, MINE));
        assert_ne!(p.of_class((MINE, true), false, false), handle);
        assert_eq!((p.read(handle, true), p.read(handle, false)), ((MINE, false), (MINE, false)));
        for function in [true, false] {
            assert_eq!(p.called(handle, function, || None), ((MINE, false), function));
            assert_eq!(p.called(MINE, function, || None), ((MINE, function), function));
        }
        // 拿句柄登记的类照句柄里记的
        assert_eq!(now(&window(&p, (handle, true), true)), (MINE, false));
        assert_eq!((p.install(&mut w, 0x5555, true), now(&w)), (handle, (0x5555, true)));
        assert_eq!((p.install(&mut w, handle, true), now(&w)), (0x5555, (MINE, false)));
        // 没给过的句柄、没有过程的，照原样
        assert_eq!(p.read(0xffff_7777, true), (0xffff_7777, true));
        assert_eq!(p.of_class((0, false), false, true), 0);
    }

    /// 真机 ansidlg.c 的 Back/AAA 到 Back/WWW。装、拆各自决定转交的版本，下一次仍能问到两版地址。
    #[test]
    fn system_dialog_tracks_each_subclass_change() {
        let p = procedures();
        let address = |a: bool| if a { 0x100 + DIALOG } else { 0x200 + DIALOG };
        for made in [true, false] {
            for install in [true, false] {
                let mut w = system(&p, DIALOG, made);
                assert_eq!(now(&w), (address(made), made));
                for restore in [false, true] {
                    let old = p.install(&mut w, MINE, install);
                    assert_eq!(old, address(install));
                    assert_eq!(p.called(old, install, || None), ((old, install), install));
                    p.install(&mut w, old, restore);
                    assert_eq!(now(&w), (address(restore), restore));
                    assert_eq!(w.shown_ansi, restore);
                }
            }
        }
    }

    /// 程序自己登记的对话框，交回来的还是窗口原来那个
    #[test]
    fn dialog_procedures_keep_their_version() {
        let p = procedures();
        let (ansi, wide) = (0x100 + DIALOG, 0x200 + DIALOG);
        for value in [ansi, wide] {
            for function in [true, false] {
                // 不是对话框的窗口照地址；是的叫它原来那个，字照地址认
                for first in [None, Some((MINE, false))] {
                    assert_eq!(p.called(value, function, || first), ((value, value == ansi), value == ansi));
                }
                for first in [(ansi, true), (wide, false)] {
                    assert_eq!(p.called(value, function, || Some(first)), (first, value == ansi));
                }
            }
        }
        for (mut w, first) in [
            (window(&p, (wide, false), true), (wide, false)),
            (window(&p, (wide, true), true), (wide, false)),
            (window(&p, (ansi, true), true), (ansi, true)),
            (window(&p, (ansi, false), true), (ansi, true)),
        ] {
            assert_eq!(now(&w), first);
            for value in [ansi, wide, p.of_window(&w, true), p.of_window(&w, false)] {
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
        assert_eq!(["Edit", "#32770", "ScrollBar", "Button"].map(slot), [EDIT, DIALOG, SCROLL, BUTTON]);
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
            ("ScrollBar", [false, true, true], [false, true, true]),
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
        assert_eq!(p.of_class((0x5555, false), false, true), 0x5555);
        assert_eq!(p.of_class((0x1_0000 << 8, false), false, true), 0xffff_ffff);
        assert_eq!(p.read(0xffff_ffff, true), (0x1_0000 << 8, false));
    }
}
