// SPDX-License-Identifier: LGPL-2.1-or-later
//! 「正在播放」和播放键（文档「SystemMediaTransportControls」）：库把放着什么交来（[`base_nt::playing`]），
//! Mac 控制中心、键盘、耳机上的键从这里交回那个库开的窗口，由它照播放器的开关告诉程序。
use super::*;
use std::sync::atomic::{AtomicU32, Ordering};

/// 收播放键的窗口，没有播放器登记就是 0
static LISTENER: AtomicU32 = AtomicU32::new(0);
/// 库那一头的 WM_PRESSED：wParam 是 APPCOMMAND_* 或 [`SEEK`]，lParam 是毫秒
const WM_PRESSED: u32 = 0x8001;
pub(crate) const SEEK: u32 = 0x100;

/// 有播放器登记了：播放键归它，不再变成按键给窗口
pub(crate) fn registered() -> bool {
    LISTENER.load(Ordering::Acquire) != 0
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// `NtPowerInformation` 的 [`base_nt::playing::NUMBER`]：第 2、3 个参数是那一份和它多大
    pub(super) fn now_playing(&self, a: &Arguments) -> Status {
        let size = a.get(2) as u32 as usize;
        if size > 17 << 20 {
            return Status::INVALID_PARAMETER;
        }
        let mut bytes = vec![0; size];
        if !self.memory.read(a.get(1), &mut bytes) {
            return Status::ACCESS_VIOLATION;
        }
        let Some(shown) = base_nt::playing::read(&bytes) else { return Status::INVALID_PARAMETER };
        LISTENER.store(if shown.enabled { shown.listener } else { 0 }, Ordering::Release);
        crate::cocoa::media::show(&shown);
        Status::SUCCESS
    }

    /// 一个命令（文档「WM_APPCOMMAND」的号）交给登记过的播放器；没有答 false
    pub(crate) fn media_command(&self, command: u32, milliseconds: u32) -> bool {
        match LISTENER.load(Ordering::Acquire) {
            0 => false,
            listener => self.post(listener.into(), WM_PRESSED, command.into(), milliseconds.into()),
        }
    }
}
