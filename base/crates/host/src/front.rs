// SPDX-License-Identifier: LGPL-2.1-or-later
//! 进程走的时候，把合用的桌面（[`base_nt::desk`]）上自己的东西收掉、前台交出去（真 Windows 的 two/fore.c 的 `leave`、`killed`：
//! 前台到别的进程最上面的窗口，它的 WM_ACTIVATEAPP 的 lParam 是 0）。
//!
//! 别的线程这时可能拿着什么锁，所以窗口表、问别的进程的连接都不碰，只看共用的牌、自己另开一条连接。

use base_nt::window::{block_of, Fallback, Left, Windows};
use std::sync::Arc;
use std::time::Duration;

/// 那边停住了（被挂起、正在调试）的，退出不为它多等
const WITHIN: Duration = Duration::from_millis(500);

/// 这个进程要走了。窗口还没销毁的，从现在起别的进程就看不见了
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) fn leave() {
    let Some(shared) = crate::shared::already_open() else { return };
    let desk = Arc::new(shared.desk());
    desk.unlock_for(base_nt::process::this_id());
    let mine = shared.my_blocks();
    if mine.is_empty() {
        return;
    }
    let windows = Windows::new();
    windows.share(desk.clone(), Box::new(crate::shared::Neighbours(shared)));
    let front = desk.front();
    let had = block_of(front.into()).is_some_and(|block| mine.contains(&block));
    let gone = windows.last_seen(front.into());
    mine.into_iter().for_each(|block| desk.clear_block(block));
    if !had || !desk.change_front(front, 0) {
        return;
    }
    let Some(gone) = gone else { return };
    let gone = Left { hwnd: front, owner: gone.owner, desktop: gone.desktop, rank: gone.rank() };
    // 挑好的那个可能正好也没了
    for _ in 0..4 {
        let next = windows.next_active(&gone, &[], Fallback::Under);
        let Some(next) = next.or_else(|| windows.next_active(&gone, &[], Fallback::Top)) else { return };
        if !desk.change_front(0, next) {
            return;
        }
        let home = block_of(next.into()).and_then(|block| shared.live_owner(block));
        let told = home.is_some_and(|home| {
            crate::peer::run_soon(home, crate::calls::FRONT_EVENT, &crate::calls::front_comes(next, 0), WITHIN)
        });
        if told || windows.card(next.into()).is_some() || !desk.change_front(next, 0) {
            return;
        }
    }
}
