// SPDX-License-Identifier: LGPL-2.1-or-later
//! 微软「GetGuiResources」「User Objects」：进程还占着多少 USER 句柄，最多同时占过多少。
//! 不同种类的峰值不能相加。各表在原来的锁内记一次增减，查数不用再拿任何一张表的锁。

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

/// 低半当前，高半峰值。两个数一起变，避免刚看到新的当前数却还查到更小的峰值。
/// 只传数，不靠它发布对象。每个进程各有一份，不和别的桌面、进程共用。
#[derive(Clone, Default)]
pub struct UserObjects(Arc<AtomicU64>);

impl UserObjects {
    pub(crate) fn add(&self) {
        let mut both = self.0.load(Relaxed);
        loop {
            let now = (both as u32).saturating_add(1);
            let next = ((both >> 32).max(u64::from(now)) << 32) | u64::from(now);
            match self.0.compare_exchange_weak(both, next, Relaxed, Relaxed) {
                Ok(_) => return,
                Err(actual) => both = actual,
            }
        }
    }

    pub(crate) fn remove(&self) {
        self.0.fetch_sub(1, Relaxed);
    }

    pub fn count(&self, peak: bool) -> u32 {
        let both = self.0.load(Relaxed);
        if peak {
            (both >> 32) as u32
        } else {
            both as u32
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cursor::Icons;
    use crate::hook::{Hooks, Install, WH_KEYBOARD_LL};
    use crate::menu::Accel;
    use crate::window::{Deferred, Window, Windows};

    /// GetGuiResources：窗口和菜单曾同时开过，后开的批次只和菜单重叠。另一个进程无关。
    #[test]
    fn peak_is_for_the_process_not_each_kind() -> Result<(), &'static str> {
        let objects = UserObjects::default();
        let windows = Windows::counted(objects.clone());
        let icons = Icons::counted(objects.clone());
        let mut batches = Deferred::counted(objects.clone());
        let a = windows.add(Window::default()).ok_or("建窗")?;
        let b = icons.create_menu(false).ok_or("建菜单")?;
        assert!(windows.remove(a.into()).is_some());
        assert!(windows.remove(a.into()).is_none());
        let c = batches.begin(8);
        assert_eq!(objects.count(false), 2);
        assert!(icons.destroy_menu(b.into()));
        assert!(batches.take(c).is_some());
        assert!(batches.take(c).is_none());
        assert!(Icons::new().create_menu(true).is_some());
        assert_eq!(objects.count(false), 0);
        assert_eq!(objects.count(true), 2);
        Ok(())
    }

    /// DestroyAcceleratorTable、DestroyMenu：拿旧句柄再删一次，不能删掉同一格的新菜单。
    #[test]
    fn stale_accelerator_cannot_release_a_menu() -> Result<(), &'static str> {
        let objects = UserObjects::default();
        let icons = Icons::counted(objects.clone());
        assert!(icons.create_accel(Vec::new()).is_none());
        let a = icons.create_accel(vec![Accel { flags: 0, key: 65, cmd: 1 }]).ok_or("建快捷键表")?;
        assert!(icons.destroy_accel(a.into()));
        let b = icons.create_menu(true).ok_or("建菜单")?;
        assert_eq!(a as u16, b as u16);
        assert!(!icons.destroy_accel(a.into()));
        assert!(!icons.destroy_accel(b.into()));
        assert_eq!(objects.count(false), 1);
        assert!(icons.destroy_menu(b.into()));
        assert_eq!(objects.count(false), 0);
        assert_eq!(objects.count(true), 1);
        Ok(())
    }

    /// LowLevelKeyboardProc：安装线程退出，自动卸下的句柄也要扣掉。只操作底座自己的表。
    #[test]
    fn hooks_leave_with_their_thread() -> Result<(), &'static str> {
        let objects = UserObjects::default();
        let mut hooks = Hooks::counted(objects.clone());
        let mut add = |owner| {
            let ask = Install { id: WH_KEYBOARD_LL, procedure: 1, module: false, thread: 0, ansi: false };
            hooks.install(ask, owner, |_| true).map_err(|_| "登记")
        };
        let a = add(1)?;
        let b = add(2)?;
        add(1)?;
        hooks.forget_keyboard_hooks(1);
        assert_eq!(objects.count(false), 1);
        assert!(hooks.remove(a).is_err());
        assert!(hooks.remove(b).is_ok());
        assert_eq!(objects.count(false), 0);
        assert_eq!(objects.count(true), 3);
        Ok(())
    }
}
