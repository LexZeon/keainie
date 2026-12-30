// SPDX-License-Identifier: LGPL-2.1-or-later
//! 复制句柄：`NtDuplicateObject`（文档「ZwDuplicateObject」「DuplicateHandle」，ADR 0171）。
//! 行为照真 Windows 的答案（tools/nt-answers/q_dup.h，「NtDuplicateObject/…」）；源、目标是别的进程的
//! 见 tools/nt-answers/chromium/xdup.c（「XD/…」），那边的句柄表由宿主去说（[`Elsewhere`]）。

use crate::handles::{Handle, HandleFlags, Handles, Lent, Opened, CURRENT_PROCESS, CURRENT_THREAD};
use crate::metrics::Rect;
use crate::process::{Process, PROCESS_DUP_HANDLE};
use crate::remote::{Outcome, Parcel};
use crate::thread::Thread;
use crate::view::View;
use crate::{Host, Object, Status};
use std::sync::Arc;

/// 文档「DuplicateHandle」的选项。别的位不管（/bad_options 照样成功）。
pub const DUPLICATE_CLOSE_SOURCE: u32 = 1;
pub const DUPLICATE_SAME_ACCESS: u32 = 2;
pub const DUPLICATE_SAME_ATTRIBUTES: u32 = 4;

/// 文档「Process Security and Access Rights」「Thread Security and Access Rights」：伪句柄有全部权限，
/// 照原样复制出来的也是（/current_process_same_access 能查）。
pub const PROCESS_ALL_ACCESS: u32 = 0x1F_FFFF;
pub const THREAD_ALL_ACCESS: u32 = 0x1F_FFFF;

/// ADR 0355。短问答复用连接，等窗口过程另开连接，收发共用调用方给的截止时刻。
#[derive(Clone, Copy, Debug)]
pub enum ReplyWait {
    Quick,
    Procedure(Option<std::time::Instant>),
}

/// 别的进程的句柄表，由宿主去说。结束了的进程都答 C000010A（XD/put_after_exit、take_after_exit、close_after_exit）。
pub trait Elsewhere<H: Host>: Send + Sync {
    /// 从 `from` 拿 `source` 指着的对象，带着它的权限和标志、它占着的名字。`close` 时一起关掉那边的：关不掉的（保护着的）留着，照样拿得到
    /// （XD/take_protected）。`source` 是 -1 时是那个进程自己（XD/their_pseudo_process）
    fn take(&self, from: &H::Process, source: Handle, close: bool) -> Result<Lent<Object<H>>, Status>;
    /// 放进 `to`，答那边的新句柄
    fn put(&self, to: &H::Process, object: Object<H>, access: u32, flags: HandleFlags) -> Result<Handle, Status>;
    /// 关掉 `from` 的 `source`
    fn close(&self, from: &H::Process, source: Handle) -> Result<(), Status>;
    /// 在 `process` 自己里面复制，答那边的新句柄
    fn within(
        &self,
        process: &H::Process,
        source: Handle,
        access: u32,
        attributes: u32,
        options: u32,
    ) -> Result<Handle, Status>;
    /// 在 `process` 里跑一个调用（[`crate::remote`]），`section` 是跟着过去的共享内存和它的权限。
    /// 答那边的状态，和要写回的每一块在那边的地址、现在的内容
    fn run(
        &self,
        process: &H::Process,
        name: &str,
        parcel: &Parcel,
        section: Option<&Opened<Object<H>>>,
    ) -> Result<Outcome, Status>;
    /// 把 `process` 挂到调试对象 `port` 上（[`crate::debug`]）；`inherit` 是它以后开的子进程也要调试
    fn debug(&self, _process: &H::Process, _port: &Arc<crate::debug::Debug>, _inherit: bool) -> Result<(), Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 窗口句柄 `window` 在别的进程占着的那一段里（[`crate::window::BLOCK`]）：是哪个进程（Mac 的进程号）。自己的、没人占的、
    /// 占着它的进程已经没了的答 None
    fn window_owner(&self, _window: u64) -> Option<u32> {
        None
    }
    /// 别的正在跑的进程，每个一条（`NtQuerySystemInformation` 第 5 类）
    fn everyone(&self) -> Vec<crate::process::Listed> {
        Vec::new()
    }
    /// 开着窗口的别的进程（Mac 的进程号）
    fn with_windows(&self) -> Vec<u32> {
        Vec::new()
    }
    /// PostThreadMessageW、GetGUIThreadInfo 只要求有队列，线程所属进程不一定开过窗口。
    fn queue_processes(&self, _thread: u32) -> Vec<u32> {
        self.with_windows()
    }
    /// 同 `run`，进程是 [`Elsewhere::window_owner`] 答的。
    fn run_in(&self, _process: u32, _name: &str, _parcel: &Parcel, _wait: ReplyWait) -> Result<Outcome, Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 同 `run_in`，说一声就走：那边停住了（被挂起、正在调试）的不等，话留着，它接着跑时照次序做，这时答 None
    fn tell(&self, _process: u32, _name: &str, _parcel: &Parcel) -> Result<Option<Outcome>, Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 往 `process` 的窗口上画以前问它（[`crate::view::View`]）；`whole` 是整个窗口的 DC。窗口不在了答错
    fn view(&self, _process: u32, _window: u32, _whole: bool) -> Result<View, Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 读 `process` 的顶层窗口 `top` 画面里 `r` 那块像素（画面坐标），一行行放进 `out`
    fn read_picture(&self, _process: u32, _top: u32, _r: Rect, _out: &mut Vec<u32>) -> Result<(), Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// `process` 的顶层窗口 `top` 在屏幕上 `area` 那块（屏幕坐标）看着是什么，单独一层：乘过透明度的 0xAARRGGBB，一行行放进 `out`
    fn read_layer(&self, _process: u32, _top: u32, _area: Rect, _out: &mut Vec<u32>) -> Result<(), Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 把 `pixels`（`r` 那块，一行行）写进那张画面，只写 `parts` 这几块（都在 `r` 里），马上上屏
    fn write_picture(
        &self,
        _process: u32,
        _top: u32,
        _r: Rect,
        _parts: &[Rect],
        _pixels: &[u32],
    ) -> Result<(), Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
}

/// 句柄指着哪个进程，能不能从它复制、复制给它（文档「DuplicateHandle」：真句柄要 PROCESS_DUP_HANDLE，XD/no_dup_right_*）。
/// 这个进程自己是 `None`。NULL 是 C0000008（/null_source_process），线程的伪句柄是 C0000024（/thread_as_target_process）。
fn which<H: Host>(handles: &Handles<Object<H>>, process: Handle) -> Result<Option<Arc<H::Process>>, Status> {
    match process {
        CURRENT_PROCESS => Ok(None),
        CURRENT_THREAD => Err(Status::OBJECT_TYPE_MISMATCH),
        handle => match handles.get(handle)? {
            Opened { object: Object::Process(_), access } if access & PROCESS_DUP_HANDLE == 0 => {
                Err(Status::ACCESS_DENIED)
            }
            Opened { object: Object::Process(p), .. } if p.is_this_process() => Ok(None),
            Opened { object: Object::Process(p), .. } => Ok(Some(p)),
            _ => Err(Status::OBJECT_TYPE_MISMATCH),
        },
    }
}

/// 复制。成功时给新句柄，0 是没建（目标进程是 NULL、只关源句柄时）。
///
/// 先查源进程，再查目标进程：目标进程是 NULL 时只能关源句柄（「关别的进程里的句柄」的用法），这时成功、新句柄是 0
/// （/null_target_process_close_source）；不关就是 C000000D（/null_target_process）。
/// 权限：照原样，或者照要的给，比源句柄多的看对象的描述符（[`Object::duplicated_access`]，没有描述符的都给，
/// /more_access_than_source），0 就是什么都不准（/no_access 等不了）。
/// 新句柄的两个标志：给了 DUPLICATE_SAME_ATTRIBUTES 照搬源句柄的（NtSetInformationObject/then_duplicate_same_attributes），
/// 不然看给的句柄属性，OBJ_INHERIT 就能继承（/then_duplicate_inherit_attribute）。不认识的位不报错（/bad_attributes）。
///
/// 源、目标是别的进程的，对象经 `elsewhere` 拿来、放过去，规矩一样。没给 `elsewhere` 的（测试）答没做。
/// 连源句柄一起关的，不成也关（文档「DuplicateHandle」的 DUPLICATE_CLOSE_SOURCE：「This occurs regardless of any error
/// status returned」），真 Windows 上权限不够、目标不对、放不过去都关（chromium/secname.c 的 `dup …`）；保护着的不关，
/// 源进程的句柄自己就不能用的也不关（`dup source_no_right`）。
#[allow(clippy::too_many_arguments)]
pub fn duplicate<H: Host>(
    handles: &Handles<Object<H>>,
    elsewhere: Option<&dyn Elsewhere<H>>,
    source_process: Handle,
    source: Handle,
    target_process: Handle,
    access: u32,
    attributes: u32,
    options: u32,
) -> Result<Handle, Status> {
    // 平常都是自己复制给自己：不去认进程
    if source_process == CURRENT_PROCESS && target_process == CURRENT_PROCESS {
        return here(handles, source, access, attributes, options);
    }
    let from = which(handles, source_process)?;
    let close_source = options & DUPLICATE_CLOSE_SOURCE != 0;
    if target_process == 0 {
        if let Some(from) = from {
            let elsewhere = elsewhere.ok_or(Status::NOT_IMPLEMENTED)?;
            // 那边没有这个句柄的先答 C0000008（XD/null_target）；关不掉的也算成功（XD/close_protected_there）
            if !close_source {
                return elsewhere.take(&from, source, false).and(Err(Status::INVALID_PARAMETER));
            }
            return match elsewhere.close(&from, source) {
                Ok(()) | Err(Status::HANDLE_NOT_CLOSABLE) => Ok(0),
                Err(status) => Err(status),
            };
        }
        if !close_source {
            return Err(Status::INVALID_PARAMETER);
        }
        // 保护着的关不掉，也算成功；没有这个句柄的不算（twenty/dbg4.c 的 `duplicate and close …`）
        return match handles.close(source) {
            Status::SUCCESS | Status::HANDLE_NOT_CLOSABLE => Ok(0),
            status => Err(status),
        };
    }
    let to = which(handles, target_process).inspect_err(|_| match (&from, elsewhere) {
        _ if !close_source => {}
        // 保护着的关不掉，留着；别的关不成的（那边结束了）没有别的办法，答的还是目标为什么不对
        (None, _) => drop(handles.close(source)),
        (Some(from), Some(elsewhere)) => drop(elsewhere.close(from, source)),
        (Some(_), None) => {}
    })?;
    if from.is_some() || to.is_some() {
        let elsewhere = elsewhere.ok_or(Status::NOT_IMPLEMENTED)?;
        let mine = from.is_none();
        let done = across(handles, elsewhere, from, source, to, access, attributes, options);
        // 源句柄在别的进程那边的，`take`、`within` 已经关过
        if mine && close_source {
            handles.close(source);
        }
        return done;
    }
    here(handles, source, access, attributes, options)
}

/// 源和目标都是这个进程自己
fn here<H: Host>(
    handles: &Handles<Object<H>>,
    source: Handle,
    access: u32,
    attributes: u32,
    options: u32,
) -> Result<Handle, Status> {
    let close_source = options & DUPLICATE_CLOSE_SOURCE != 0;
    let same_access = options & DUPLICATE_SAME_ACCESS != 0;
    let same_attributes = options & DUPLICATE_SAME_ATTRIBUTES != 0;
    let given = HandleFlags::from_attributes(attributes);
    // 伪句柄复制出真句柄；伪句柄本身关不掉，一起关源句柄时什么都不做（/current_process_close_source）
    let (object, all) = match pseudo(source)? {
        Some(Opened { object, access }) => (object, access),
        None => {
            let access = |object: &Object<H>, has| {
                if same_access {
                    Ok(has)
                } else {
                    object.duplicated_access(has, access)
                }
            };
            let flags = |has| if same_attributes { has } else { given };
            return handles.duplicate(source, access, flags, close_source);
        }
    };
    // 伪句柄没有标志，照搬就是什么都没有
    let flags = if same_attributes { HandleFlags::default() } else { given };
    let access = if same_access { all } else { object.duplicated_access(all, access)? };
    Ok(handles.insert_with(object, access, flags, None))
}

/// 伪句柄指着的：这个进程、调用的线程，全部权限。不是伪句柄的是 `None`
fn pseudo<H: Host>(source: Handle) -> Result<Option<Opened<Object<H>>>, Status> {
    let (object, access) = match source {
        CURRENT_PROCESS => {
            (Object::Process(Arc::new(H::Process::this().ok_or(Status::NOT_IMPLEMENTED)?)), PROCESS_ALL_ACCESS)
        }
        CURRENT_THREAD => (Object::Thread(Thread::current().ok_or(Status::NOT_IMPLEMENTED)?), THREAD_ALL_ACCESS),
        _ => return Ok(None),
    };
    Ok(Some(Opened { object, access }))
}

/// 源、目标里有别的进程（`None` 是这个进程自己）。源和目标是同一个别的进程时，整件事交给它自己做，
/// 新句柄落在哪个号码、保护着的关不关，和在自己进程里复制一样。
///
/// 有名字的对象，新句柄也占着名字：源句柄关了、那个进程没了，按名字照样找得到（文档「Object Names」，tools/nt-answers/names.c 的
/// `given_*`、`moved`、`fetched`、`grabbed`）。放进别的进程的，这边的 `name` 拿到那边放好，中间名字不断
#[allow(clippy::too_many_arguments)]
fn across<H: Host>(
    handles: &Handles<Object<H>>,
    elsewhere: &dyn Elsewhere<H>,
    from: Option<Arc<H::Process>>,
    source: Handle,
    to: Option<Arc<H::Process>>,
    access: u32,
    attributes: u32,
    options: u32,
) -> Result<Handle, Status> {
    let close_source = options & DUPLICATE_CLOSE_SOURCE != 0;
    if let (Some(from), Some(to)) = (&from, &to) {
        if from.id() == to.id() && source != CURRENT_THREAD {
            return elsewhere.within(from, source, access, attributes, options);
        }
    }
    let lent = match &from {
        // 线程的伪句柄总是调用的这条线程，不管源进程是谁（XD/their_pseudo_thread_is_mine）。`take` 找到了就关，拿不成也关
        Some(from) if source != CURRENT_THREAD => elsewhere.take(from, source, close_source)?,
        _ => match pseudo(source)? {
            Some(opened) => Lent { opened, flags: HandleFlags::default(), name: None },
            None => handles.lend(source)?,
        },
    };
    let Lent { opened, flags: has, name } = lent;
    let access = match options & DUPLICATE_SAME_ACCESS {
        0 => opened.object.duplicated_access(opened.access, access)?,
        _ => opened.access,
    };
    let flags = if options & DUPLICATE_SAME_ATTRIBUTES != 0 { has } else { HandleFlags::from_attributes(attributes) };
    let Some(to) = to else { return Ok(handles.insert_with(opened.object, access, flags, name)) };
    let put = elsewhere.put(&to, opened.object, access, flags);
    drop(name);
    put
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bare::Bare;
    use crate::Event;

    /// 别的进程：2 号是跑着的子进程，3 号结束了
    struct Kid(u32);
    impl Process for Kid {
        fn is_this_process(&self) -> bool {
            self.0 == 1
        }
        fn id(&self) -> u32 {
            self.0
        }
        fn end(&self, _: u32) -> Result<(), Status> {
            Err(Status::NOT_IMPLEMENTED)
        }
    }
    type Os = Bare<Kid>;
    type Table = Handles<Object<Os>>;

    /// 子进程那边的句柄表
    #[derive(Default)]
    struct There(Table, std::sync::Mutex<Option<std::sync::Weak<crate::handles::NameHold>>>);
    impl There {
        fn up(&self, kid: &Kid) -> Result<&Table, Status> {
            if kid.0 == 3 {
                Err(Status::PROCESS_IS_TERMINATING)
            } else {
                Ok(&self.0)
            }
        }
    }
    impl Elsewhere<Os> for There {
        fn take(&self, from: &Kid, source: Handle, close: bool) -> Result<Lent<Object<Os>>, Status> {
            let table = self.up(from)?;
            let lent = table.lend(source)?;
            if close {
                table.close(source);
            }
            Ok(lent)
        }
        fn put(&self, to: &Kid, object: Object<Os>, access: u32, flags: HandleFlags) -> Result<Handle, Status> {
            // 放的时候，这边的名字还占着
            if let Some(name) = self.1.lock().unwrap().take() {
                assert!(name.strong_count() > 0, "那边还没放好，名字先没了");
            }
            Ok(self.up(to)?.insert_with(object, access, flags, None))
        }
        fn close(&self, from: &Kid, source: Handle) -> Result<(), Status> {
            match self.up(from)?.close(source) {
                Status::SUCCESS => Ok(()),
                status => Err(status),
            }
        }
        fn within(&self, kid: &Kid, source: Handle, access: u32, attrs: u32, options: u32) -> Result<Handle, Status> {
            duplicate(self.up(kid)?, None, CURRENT_PROCESS, source, CURRENT_PROCESS, access, attrs, options)
        }
        fn run(&self, _: &Kid, _: &str, _: &Parcel, _: Option<&Opened<Object<Os>>>) -> Result<Outcome, Status> {
            Err(Status::NOT_IMPLEMENTED)
        }
    }

    /// 有名字的对象（tools/nt-answers/names.c 的 `given_event`、`moved`、`fetched`、`grabbed`）：新句柄也占着名字，源句柄关了名字还在，
    /// 新句柄也关了才没。交给别的进程的，那边放好以前这边一直拿着，带 DUPLICATE_CLOSE_SOURCE 的也是
    #[test]
    fn a_duplicate_from_another_process_keeps_the_name() {
        use crate::handles::NameHold;
        const SAME: u32 = DUPLICATE_SAME_ACCESS;
        const MOVE: u32 = DUPLICATE_CLOSE_SOURCE | DUPLICATE_SAME_ACCESS;
        let (here, there) = (Table::default(), There::default());
        let process = |id| here.insert(Object::Process(Arc::new(Kid(id))), PROCESS_ALL_ACCESS);
        let (me, kid) = (CURRENT_PROCESS, process(2));
        let named = |table: &Table| {
            let hold = Arc::new(NameHold::default());
            let name = Arc::downgrade(&hold);
            (table.insert_named(Object::Event(Arc::new(Event::new(false, false))), 0x1F_0003, Some(hold)), name)
        };
        for (options, both) in [(SAME, true), (MOVE, false)] {
            let (source, name) = named(&there.0);
            let taken = duplicate(&here, Some(&there), kid, source, me, 0, 0, options).unwrap();
            assert_eq!(there.0.get(source).is_ok(), both);
            there.0.close(source);
            assert_eq!(name.strong_count(), 1, "源句柄关了，拿来的还占着名字");
            here.close(taken);
            assert_eq!(name.strong_count(), 0);

            let (source, name) = named(&here);
            *there.1.lock().unwrap() = Some(name.clone());
            duplicate(&here, Some(&there), me, source, kid, 0, 0, options).unwrap();
            assert_eq!(there.1.lock().unwrap().take().map(|_| ()), None, "那边放的时候看过了");
            here.close(source);
            // 在那边它自己里面复制
            let (source, name) = named(&there.0);
            let again = duplicate(&here, Some(&there), kid, source, kid, 0, 0, options).unwrap();
            there.0.close(source);
            assert_eq!(name.strong_count(), usize::from(there.0.get(again).is_ok()));
        }
    }

    /// 只能等的事件：要改它（2），描述符是空的，不给
    fn low(table: &Table) -> Handle {
        let empty = crate::security::Given::nobody();
        table.insert(Object::Event(Arc::new(Event::new(false, false))).secure(Some(empty)), 0x10_0000)
    }

    /// 真 Windows（tools/nt-answers/chromium/secname.c 的 `dup …`，Server 2025）：带 DUPLICATE_CLOSE_SOURCE 的，
    /// 复制不成也关源句柄；保护着的、没带的、源进程的句柄不能用的不关
    #[test]
    fn a_failed_duplicate_still_closes_the_source() {
        const CLOSE: u32 = DUPLICATE_CLOSE_SOURCE;
        const ALL: u32 = PROCESS_ALL_ACCESS;
        let (here, there) = (Table::default(), There::default());
        let process = |id, access| here.insert(Object::Process(Arc::new(Kid(id))), access);
        let (me, kid, gone) = (CURRENT_PROCESS, process(2, ALL), process(3, ALL));
        let (closed_to_me, event) = (process(2, 0x1000), low(&here));
        let (denied, bad) = (Status::ACCESS_DENIED, Status::INVALID_HANDLE);
        for (what, from, to, access, options, status, alive) in [
            ("access", me, me, 2, CLOSE, denied, false),
            ("access_not_close", me, me, 2, 0, denied, true),
            ("bad_target", me, 0x7FFC, 0, CLOSE | 2, bad, false),
            ("bad_target_not_close", me, 0x7FFC, 0, 2, bad, true),
            ("target_not_a_process", me, event, 0, CLOSE | 2, Status::OBJECT_TYPE_MISMATCH, false),
            ("target_no_right", me, closed_to_me, 0, CLOSE | 2, denied, false),
            ("to_kid_access", me, kid, 2, CLOSE, denied, false),
            ("to_kid_access_not_close", me, kid, 2, 0, denied, true),
            ("to_gone", me, gone, 0, CLOSE | 2, Status::PROCESS_IS_TERMINATING, false),
            ("from_kid_access", kid, me, 2, CLOSE, denied, false),
            ("from_kid_bad_target", kid, 0x7FFC, 0, CLOSE | 2, bad, false),
            ("from_kid_bad_target_not_close", kid, 0x7FFC, 0, 2, bad, true),
            ("within_kid_access", kid, kid, 2, CLOSE, denied, false),
            ("source_no_right", closed_to_me, me, 0, CLOSE | 2, denied, true),
        ] {
            let table = if from == kid { &there.0 } else { &here };
            let source = low(table);
            let done = duplicate(&here, Some(&there), from, source, to, access, 0, options);
            assert_eq!((done, table.get(source).is_ok()), (Err(status), alive), "{what}");
            // 保护着的，怎么都不关
            let kept = low(table);
            table.protect_from_close(kept, true).unwrap();
            assert_eq!(duplicate(&here, Some(&there), from, kept, to, access, 0, options), Err(status), "{what}");
            assert!(table.get(kept).is_ok(), "{what}：保护着的");
        }
        // 关掉的号码空出来了，只还一次：接着开的两个不会是同一个号码
        let source = low(&here);
        assert_eq!(duplicate(&here, Some(&there), me, source, me, 2, 0, CLOSE), Err(denied));
        let (one, two) = (low(&here), low(&here));
        assert_eq!((one, one != two), (source, true));
    }
}
