// SPDX-License-Identifier: LGPL-2.1-or-later
//! 进程走的时候，把合用的桌面（[`base_nt::desk`]）上自己的东西收掉、前台交出去（真 Windows 的 two/fore.c 的 `leave`、`killed`：
//! 前台到别的进程最上面的窗口，它的 WM_ACTIVATEAPP 的 lParam 是 0）；被强行结束的来不及，等着它的进程替它做（`gone1` 到 `gone4`）。
//!
//! 别的线程这时可能拿着什么锁，所以窗口表、问别的进程的连接都不碰，只看共用的牌、自己另开一条连接。

use crate::shared::Shared;
use base_nt::desk::Desk;
use base_nt::window::{block_of, Fallback, Windows};
use std::sync::Arc;
use std::time::Duration;

/// 那边停住了（被挂起、正在调试）的，退出不为它多等
const WITHIN: Duration = Duration::from_millis(500);

/// 这个进程要走了。窗口还没销毁的，从现在起别的进程就看不见了
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) fn leave() {
    let Some(shared) = crate::shared::already_open() else { return };
    let desk = shared.desk();
    let me = base_nt::process::this_id();
    desk.unlock_for(me);
    desk.keyboard_leaves(me, true);
    shared.my_blocks().into_iter().for_each(|block| desk.bury(block));
    pass_on(shared, desk);
}

/// 进程 `mac` 没了，它的句柄还没说：窗口马上收掉，前台是它的交给下一个。等着它的看见它结束的时候，都已经是这样
/// （真 Windows 2025 的 two/order.c 的 `dead`、fore.c 的 `gone3`：等到了马上问，窗口一扇也不在；谁也没问前台，下一扇自己激活）。
///
/// 谁也没拿着它的句柄的，等下一个问前台的人（[`crate::calls`] 的 `front_window`）
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) fn process_gone(mac: u32) {
    if let Some(shared) = crate::shared::already_open() {
        let desk = shared.desk();
        desk.keyboard_leaves(base_nt::process::id_from_mac(mac), true);
        // 正按着键被杀的，那一次变不完；别人的一次几微秒，过一会儿数还一样的就是它
        if let Some(stuck) = desk.still_changing() {
            std::thread::sleep(std::time::Duration::from_millis(2));
            desk.give_up(stuck);
        }
        if shared.bury(mac) {
            pass_on(shared, shared.desk());
        }
    }
}

/// 前台窗口的进程没了的（[`Desk::gone`]），交给下一个
fn pass_on(shared: &'static Shared, desk: Desk) {
    let front = desk.front();
    let for_nobody = desk.is_for_nobody(front);
    let Some(gone) = desk.gone(front).filter(|_| desk.change_front(front, 0) && !for_nobody) else { return };
    let (desk, windows) = (Arc::new(desk), Windows::new());
    windows.share(desk.clone(), Box::new(crate::shared::Everyone(shared)));
    // 挑好的那个可能正好也没了
    for _ in 0..4 {
        let next = windows.next_active(&gone, &[], Fallback::Under);
        let Some(next) = next.or_else(|| windows.next_active(&gone, &[], Fallback::Top)) else { return };
        if !desk.change_front(0, next) {
            return;
        }
        // 是自己的也走套接字：这条线程不在程序里，叫不到自己的窗口表
        let home = block_of(next.into()).map(|block| shared.live_owner(block).unwrap_or_else(std::process::id));
        let told = home.is_some_and(|home| {
            crate::peer::run_soon(home, crate::calls::FRONT_EVENT, &crate::calls::front_comes(next, 0), WITHIN)
        });
        if told || windows.card(next.into()).is_some() || !desk.change_front(next, 0) {
            return;
        }
    }
}
