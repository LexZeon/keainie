// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口类（ADR 0228）：`RegisterClassExW`、`GetClassInfoExW`、`UnregisterClassW` 后面的那张表。
//!
//! 文档「About Window Classes」「RegisterClassExW」「GetClassInfoExW」「UnregisterClassW」「WNDCLASSEXW」，
//! 细处照真 Windows 2022、2025 的答案（`tools/nt-answers/window/` 的 `Window/class_*`，ADR 0227，两版一样）：
//! - 类的原子是字符串原子（0xC000 以上），名字的规矩和原子一样：不分大小写，255 个字可以，256 个字 87，空的 123。
//!   原子在窗口系统自己那张表里（[`crate::atom::Atoms`] 另一份，ADR 0228），同名的类共用一个原子：别的实例注册同名的、注销以后再注册，都是同一个。
//! - 按（实例、名字）分：同一个实例重名 1410；别的实例可以注册同名的；查只找得到自己实例的和全局类（CS_GLOBALCLASS）；
//!   全局类别的实例再注册同名的 1410。
//! - cbSize 不是 80（64 位）、额外字节是负的 87；没有窗口过程照样成功。
//! - 注销：没有的 1411。
//!
//! 没问过的先这样：查的时候先找自己实例的、再找全局的；注销也是这样找；全局类和别的实例已有的局部类同名照样能注册。

use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::atom::Table;
use crate::Status;

/// 文档「WNDCLASSEXW」64 位的大小
pub const SIZE: u32 = 80;
/// 文档「Window Class Styles」
pub const CS_GLOBALCLASS: u32 = 0x4000;

/// 系统错误码（文档「System Error Codes」）
pub const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
pub const ERROR_INVALID_PARAMETER: u32 = 87;
pub const ERROR_INVALID_NAME: u32 = 123;
pub const ERROR_CLASS_ALREADY_EXISTS: u32 = 1410;
pub const ERROR_CLASS_DOES_NOT_EXIST: u32 = 1411;

/// 系统自带的一个类（ADR 0286）：程序不用注册就能用，哪个实例都查得到，实例是 0
pub struct Builtin {
    pub name: &'static str,
    pub style: u32,
    pub window_extra: i32,
    /// 背景：系统颜色号加 1，0 是没有
    pub background: u64,
    /// 光标：IDC_ARROW、IDC_IBEAM 或者没有（0）。底座还没有光标，先都不给（见 ADR 0286「没做的」）
    pub cursor: u32,
    /// 窗口过程在 user32 交来的那张表（NtUserInitializeClientPfnArrays）里的第几个
    pub procedure: usize,
}

pub const IDC_ARROW: u32 = 32512;
pub const IDC_IBEAM: u32 = 32513;

/// 系统自带的类：真 Windows 2022、2025 的 `Window/builtin_*`（GetClassInfoExW(NULL, 名字)：实例 0、类的额外字节 0、没有图标）。
/// ScrollBar 的样式两版不一样（2022 是 0x8B，2025 是 0x88），照新的那版。
/// 窗口过程的号是借来的 user32 交表时的次序（接口照 Wine 的 ntuser.h：滚动条 0、消息窗口 1、菜单 2、桌面 3、DefWindowProc 4、
/// 图标标题 5、按钮 7、组合框 8、组合框的列表 9、对话框 10、编辑框 11、列表框 12、MDI 客户区 13、静态 14、输入法 15）
#[rustfmt::skip]
pub const BUILTINS: [Builtin; 14] = [
    Builtin { name: "Button", style: 0x8B, window_extra: 8, background: 0, cursor: IDC_ARROW, procedure: 7 },
    Builtin { name: "ComboBox", style: 0x8B, window_extra: 8, background: 0, cursor: IDC_ARROW, procedure: 8 },
    Builtin { name: "ComboLBox", style: 0x808, window_extra: 8, background: 0, cursor: IDC_ARROW, procedure: 9 },
    Builtin { name: "#32770", style: 0x808, window_extra: 30, background: 0, cursor: IDC_ARROW, procedure: 10 },
    Builtin { name: "Edit", style: 0x88, window_extra: 8, background: 0, cursor: IDC_IBEAM, procedure: 11 },
    Builtin { name: "ListBox", style: 0x88, window_extra: 8, background: 0, cursor: IDC_ARROW, procedure: 12 },
    Builtin { name: "MDIClient", style: 0, window_extra: 16, background: 13, cursor: IDC_ARROW, procedure: 13 },
    Builtin { name: "ScrollBar", style: 0x88, window_extra: 80, background: 0, cursor: IDC_ARROW, procedure: 0 },
    Builtin { name: "Static", style: 0x88, window_extra: 8, background: 0, cursor: IDC_ARROW, procedure: 14 },
    Builtin { name: "#32768", style: 0x20808, window_extra: 24, background: 5, cursor: 0, procedure: 2 },
    Builtin { name: "#32772", style: 0, window_extra: 0, background: 0, cursor: IDC_ARROW, procedure: 5 },
    Builtin { name: "IME", style: 0, window_extra: 8, background: 0, cursor: IDC_ARROW, procedure: 15 },
    Builtin { name: "Message", style: 0, window_extra: 4, background: 0, cursor: IDC_ARROW, procedure: 1 },
    Builtin { name: "#32769", style: 8, window_extra: 0, background: 2, cursor: IDC_ARROW, procedure: 3 },
];

/// 注册时给的、查的时候读回来的那些（WNDCLASSEXW 里除了 cbSize、菜单名、类名的；菜单名是调用的那一边留着的，在 [`Class::kept`] 里）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Fields {
    pub style: u32,
    pub procedure: u64,
    pub class_extra: i32,
    pub window_extra: i32,
    pub instance: u64,
    pub icon: u64,
    pub cursor: u64,
    pub background: u64,
    pub small_icon: u64,
}

/// 注册时交过来的
pub struct Registration<T> {
    /// cbSize
    pub size: u32,
    pub fields: Fields,
    /// 用 A 版注册的
    pub ansi: bool,
    /// 系统里的类（按钮这些）
    pub system: bool,
    /// 名字开头有几个字是版本（清单点名第 6 版公共控件的程序，它的树是 `6.0.2600.2982!SysTreeView32`，和不点名的不是一个类）
    pub version: usize,
    pub kept: T,
}

/// 一个类
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Class<T> {
    pub atom: u16,
    /// 不带版本的名字的原子：程序问类名、照类名找窗口的时候是这个（文档「Enabling Visual Styles」：程序照样用原来的类名；
    /// Window/cv_name_*、cv_find_*）。没有版本的和 `atom` 一样
    pub base: u16,
    pub fields: Fields,
    /// 用 A 版注册的（窗口过程收 ANSI 的消息）
    pub ansi: bool,
    /// 系统里的类（按钮这些）
    pub system: bool,
    /// 系统里的类和 CS_GLOBALCLASS：哪个实例都查得到
    pub global: bool,
    /// 调用的那一边要留着的东西（借来的 user32 的菜单名），注销时还回去
    pub kept: T,
    /// 类多出来的字节（cbClsExtra，注册时全是 0；文档「Extra Class Memory」）
    pub extra: Vec<u8>,
}

/// 一个进程的窗口类
pub struct Classes<T> {
    list: Mutex<Vec<Class<T>>>,
}

impl<T> Default for Classes<T> {
    fn default() -> Self {
        Classes { list: Mutex::new(Vec::new()) }
    }
}

/// 原子的错误换成系统错误码：空名字 C0000033 是 123，太长 C000000D 是 87
fn atom_error(status: Status) -> u32 {
    match status {
        Status::OBJECT_NAME_INVALID => ERROR_INVALID_NAME,
        Status::NO_MEMORY => ERROR_NOT_ENOUGH_MEMORY,
        _ => ERROR_INVALID_PARAMETER,
    }
}

impl<T: Clone> Classes<T> {
    pub fn new() -> Classes<T> {
        Classes::default()
    }

    // 持锁时只查表、改表，上一个持锁的线程崩了，表也是完整的
    fn lock(&self) -> MutexGuard<'_, Vec<Class<T>>> {
        self.list.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 注册：答原子，失败答系统错误码
    pub fn register(&self, atoms: &impl Table, name: &[u16], registration: Registration<T>) -> Result<u16, u32> {
        let Registration { size, fields, ansi, system, version, kept } = registration;
        if size != SIZE || fields.class_extra < 0 || fields.window_extra < 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let global = system || fields.style & CS_GLOBALCLASS != 0;
        let mut list = self.lock();
        // 先看名字对不对、有没有同名的，再加原子的引用：失败的不留引用
        if let Ok(atom) = atoms.find(name) {
            if list.iter().any(|c| c.atom == atom && (c.global || c.fields.instance == fields.instance)) {
                return Err(ERROR_CLASS_ALREADY_EXISTS);
            }
        }
        let atom = atoms.add(name).map_err(atom_error)?;
        let base = match name.get(version..) {
            Some(rest) if version != 0 && !rest.is_empty() => atoms.add(rest).map_err(|status| {
                let _ = atoms.delete(atom);
                atom_error(status)
            })?,
            _ => atom,
        };
        let extra = vec![0; fields.class_extra.min(crate::long::MOST_EXTRA as i32) as usize];
        list.push(Class { atom, base, fields, ansi, system, global, kept, extra });
        Ok(atom)
    }

    /// 第几个：先找这个实例的，再找全局的
    fn position(
        list: &[Class<T>],
        atoms: &impl Table,
        name: &[u16],
        instance: u64,
        any_for_zero: bool,
    ) -> Option<usize> {
        let atom = atoms.find(name).ok()?;
        let named = |c: &Class<T>| c.atom == atom;
        // 建窗口时实例给 0（`any_for_zero`）的哪个实例注册的都算，先找不是全局的（真 Windows 的 `Window/layout_*`：
        // CreateWindowExW 的 hInstance 给 NULL 也建得出来；Wine 的 win32u 也是这样）
        list.iter()
            .position(|c| named(c) && c.fields.instance == instance)
            .or_else(|| list.iter().position(|c| named(c) && any_for_zero && instance == 0 && !c.global))
            .or_else(|| list.iter().position(|c| named(c) && c.global))
    }

    /// 查：没有的答 None（错误码借来的 user32 自己设）
    pub fn find(&self, atoms: &impl Table, name: &[u16], instance: u64) -> Option<Class<T>> {
        let list = self.lock();
        Self::position(&list, atoms, name, instance, true).map(|at| list[at].clone())
    }

    /// 窗口的类（窗口记的是原子）：先找实例是 `instance` 的，再找全局的，再找别的实例的
    pub fn by_atom(&self, atom: u16, instance: u64) -> Option<Class<T>> {
        let list = self.lock();
        let named = || list.iter().filter(|c| c.atom == atom);
        named()
            .find(|c| c.fields.instance == instance)
            .or_else(|| named().find(|c| c.global))
            .or_else(|| named().next())
            .cloned()
    }

    /// 对窗口的类做 `f`（SetClassLongPtr）；怎么找同 [`Self::by_atom`]。`f` 里不要再碰类的表
    pub fn with<R>(&self, atom: u16, instance: u64, f: impl FnOnce(&mut Class<T>) -> R) -> Option<R> {
        let mut list = self.lock();
        let at = list
            .iter()
            .position(|c| c.atom == atom && c.fields.instance == instance)
            .or_else(|| list.iter().position(|c| c.atom == atom && c.global))
            .or_else(|| list.iter().position(|c| c.atom == atom))?;
        list.get_mut(at).map(f)
    }

    /// 全局的类里光标还是系统光标的号（IDC_*，0x10000 以下、不是 0）的那几个号，不重复（ADR 0287）：
    /// 自带的类注册时记号，等能回调 user32 的 LoadImage 时再换成句柄（[`Self::set_system_cursor`]）
    pub fn system_cursor_ids(&self) -> Vec<u32> {
        let mut ids: Vec<u32> = self
            .lock()
            .iter()
            .filter(|c| c.global && c.fields.cursor != 0 && c.fields.cursor < 0x1_0000)
            .map(|c| c.fields.cursor as u32)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// 全局的类里光标是 `id` 这个号的，换成 `handle`
    pub fn set_system_cursor(&self, id: u32, handle: u64) {
        for c in self.lock().iter_mut().filter(|c| c.global && c.fields.cursor == u64::from(id)) {
            c.fields.cursor = handle;
        }
    }

    /// 注销：答注册时留着的东西，没有的答 1411。原子的引用放掉一个
    pub fn unregister(&self, atoms: &impl Table, name: &[u16], instance: u64) -> Result<T, u32> {
        let mut list = self.lock();
        let at = Self::position(&list, atoms, name, instance, false).ok_or(ERROR_CLASS_DOES_NOT_EXIST)?;
        let class = list.remove(at);
        let _ = atoms.delete(class.atom);
        if class.base != class.atom {
            let _ = atoms.delete(class.base);
        }
        Ok(class.kept)
    }

    /// 进程要走了：注册着的类占的原子都放掉。表是整个桌面一份的，不放的话用过一次的名字一直占着格子
    pub fn let_go(&self, atoms: &impl Table) {
        for class in std::mem::take(&mut *self.lock()) {
            let _ = atoms.delete(class.atom);
            if class.base != class.atom {
                let _ = atoms.delete(class.base);
            }
        }
    }

    /// 类的原子 → 不带版本的名字的原子（[`Class::base`]）；已经注销的、没有的答它自己
    pub fn base(&self, atom: u16) -> u16 {
        self.lock().iter().find(|c| c.atom == atom).map_or(atom, |c| c.base)
    }
}

#[cfg(test)]
mod tests {
    /// 自带的类（ADR 0286）：名字不重复，窗口过程的号在 user32 交的表里（17 格），#32770 这几个是整数原子
    #[test]
    fn builtin_classes_fit_the_procedure_table() {
        let mut names: Vec<&str> = BUILTINS.iter().map(|b| b.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), BUILTINS.len());
        assert!(BUILTINS.iter().all(|b| b.procedure < 17));
        let dialog = BUILTINS.iter().find(|b| b.name == "#32770").unwrap();
        assert_eq!((dialog.style, dialog.window_extra, dialog.procedure), (0x808, 30, 10));
    }

    use super::*;
    use crate::atom::Atoms;

    /// 自带的类先记系统光标的号，装好以后换成句柄；程序自己的类不动（ADR 0287）
    #[test]
    fn system_cursor_ids_become_handles() {
        let atoms = Atoms::new();
        let classes: Classes<()> = Classes::new();
        let system = |cursor| Registration {
            version: 0,
            size: SIZE,
            fields: Fields { cursor, ..Fields::default() },
            ansi: false,
            system: true,
            kept: (),
        };
        classes.register(&atoms, &wide("Button"), system(u64::from(IDC_ARROW))).unwrap();
        classes.register(&atoms, &wide("Edit"), system(u64::from(IDC_IBEAM))).unwrap();
        classes.register(&atoms, &wide("Static"), system(u64::from(IDC_ARROW))).unwrap();
        classes.register(&atoms, &wide("#32768"), system(0)).unwrap();
        let own = Registration {
            version: 0,
            size: SIZE,
            fields: Fields { cursor: 0x1234, instance: 7, ..Fields::default() },
            ansi: false,
            system: false,
            kept: (),
        };
        classes.register(&atoms, &wide("Mine"), own).unwrap();
        assert_eq!(classes.system_cursor_ids(), vec![IDC_ARROW, IDC_IBEAM]);
        classes.set_system_cursor(IDC_ARROW, 0x1_0021);
        classes.set_system_cursor(IDC_IBEAM, 0x1_0023);
        assert!(classes.system_cursor_ids().is_empty());
        assert_eq!(classes.find(&atoms, &wide("Static"), 0).unwrap().fields.cursor, 0x1_0021);
        assert_eq!(classes.find(&atoms, &wide("Edit"), 0).unwrap().fields.cursor, 0x1_0023);
        assert_eq!(classes.find(&atoms, &wide("#32768"), 0).unwrap().fields.cursor, 0);
        assert_eq!(classes.find(&atoms, &wide("Mine"), 7).unwrap().fields.cursor, 0x1234);
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    fn plain(instance: u64) -> Registration<()> {
        let fields = Fields { instance, procedure: 0x1000, ..Fields::default() };
        Registration { size: SIZE, fields, ansi: false, system: false, version: 0, kept: () }
    }

    /// 失败的注册不留原子的引用：注销以后原子就没了，再注册别的名字用回这个号
    #[test]
    fn a_refused_registration_keeps_no_reference() {
        let (atoms, classes) = (Atoms::new(), Classes::<()>::new());
        let a = classes.register(&atoms, &wide("A"), plain(1)).unwrap();
        assert_eq!(classes.register(&atoms, &wide("a"), plain(1)), Err(ERROR_CLASS_ALREADY_EXISTS));
        classes.unregister(&atoms, &wide("A"), 1).unwrap();
        assert!(atoms.find(&wide("A")).is_err());
        assert_eq!(classes.register(&atoms, &wide("B"), plain(1)), Ok(a));
    }

    /// 建窗口时实例给 0：哪个实例注册的都找得到（真 Windows 的 `Window/layout_*`）；注销时给 0 不算
    #[test]
    fn a_zero_instance_finds_any_class_when_creating() {
        let (atoms, classes) = (Atoms::new(), Classes::<()>::new());
        classes.register(&atoms, &wide("A"), plain(0x4000_0000)).unwrap();
        assert!(classes.find(&atoms, &wide("A"), 0).is_some());
        assert!(classes.find(&atoms, &wide("A"), 7).is_none());
        assert_eq!(classes.unregister(&atoms, &wide("A"), 0), Err(ERROR_CLASS_DOES_NOT_EXIST));
    }

    /// 两个实例共用一个原子：都注销了原子才没了
    #[test]
    fn the_atom_lives_while_any_instance_has_the_class() {
        let (atoms, classes) = (Atoms::new(), Classes::<()>::new());
        let a = classes.register(&atoms, &wide("A"), plain(1)).unwrap();
        assert_eq!(classes.register(&atoms, &wide("A"), plain(2)), Ok(a));
        classes.unregister(&atoms, &wide("A"), 1).unwrap();
        assert_eq!(atoms.find(&wide("A")), Ok(a));
        classes.unregister(&atoms, &wide("A"), 2).unwrap();
        assert!(atoms.find(&wide("A")).is_err());
    }

    /// 系统里的类算全局的
    #[test]
    fn system_classes_are_global() {
        let (atoms, classes) = (Atoms::new(), Classes::<()>::new());
        classes.register(&atoms, &wide("Button"), Registration { system: true, ..plain(7) }).unwrap();
        assert!(classes.find(&atoms, &wide("BUTTON"), 9).is_some_and(|c| c.global));
    }

    /// 清单点名第 6 版的类和没点名的是两个，名字答一样的（Window/cv_name_tree、cv_name_tree_with、cv_atom_tree）
    #[test]
    fn a_versioned_class_answers_its_plain_name() {
        let (classes, atoms) = (Classes::default(), Atoms::new());
        let system = |procedure| {
            let fields = Fields { procedure, ..Fields::default() };
            Registration { size: SIZE, fields, ansi: false, system: true, version: 0, kept: () }
        };
        let plain = classes.register(&atoms, &wide("Tree"), system(1)).unwrap();
        let six = classes.register(&atoms, &wide("6.0!Tree"), Registration { version: 4, ..system(2) }).unwrap();
        assert_ne!(plain, six);
        assert_eq!((classes.base(plain), classes.base(six), classes.base(0xC999)), (plain, plain, 0xC999));
        assert_eq!(classes.find(&atoms, &wide("Tree"), 0).unwrap().fields.procedure, 1);
        assert_eq!(classes.find(&atoms, &wide("6.0!Tree"), 0).unwrap().fields.procedure, 2);
        // 原子的引用跟着还：两个类都注销以后名字不在了
        classes.unregister(&atoms, &wide("Tree"), 0).unwrap();
        assert_eq!(atoms.find(&wide("Tree")), Ok(plain));
        classes.unregister(&atoms, &wide("6.0!Tree"), 0).unwrap();
        assert!(atoms.find(&wide("Tree")).is_err());
    }
}
