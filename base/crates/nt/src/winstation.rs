// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口站和桌面（窗口层第七轮探路，ADR 0214「后来」）。
//!
//! 文档「Window Stations」「Desktops」：交互的窗口站叫 WinSta0，程序默认在它的 Default 桌面上；
//! 真 Windows 的窗口题（`tools/nt-answers/window/`，Server 2022、2025）也是 Window/station = WinSta0、看得见，Window/desktop = Default。
//! 现在每个进程只有这一个窗口站、一个桌面，不能建、不能换（CreateWindowStation、SetThreadDesktop 以后做）。

use std::sync::Arc;

/// 文档「GetUserObjectInformationW」的 nIndex
pub const UOI_FLAGS: u32 = 1;
pub const UOI_NAME: u32 = 2;
pub const UOI_TYPE: u32 = 3;

/// 文档「USEROBJECTFLAGS」：窗口站有能显示的东西
pub const WSF_VISIBLE: u32 = 1;

/// 文档「Window Station Security and Access Rights」：WINSTA_ALL_ACCESS（0x37F）加上标准权限
pub const WINSTA_ALL_ACCESS: u32 = 0xF_037F;
/// 文档「Desktop Security and Access Rights」：DESKTOP_READOBJECTS 到 DESKTOP_SWITCHDESKTOP（0x1FF）加上标准权限
pub const DESKTOP_ALL_ACCESS: u32 = 0xF_01FF;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    WindowStation,
    Desktop,
}

/// 一个窗口站或者桌面
#[derive(Debug)]
pub struct UserObject {
    kind: Kind,
    name: &'static str,
}

impl UserObject {
    pub fn window_station() -> Arc<UserObject> {
        Arc::new(UserObject { kind: Kind::WindowStation, name: "WinSta0" })
    }
    pub fn desktop() -> Arc<UserObject> {
        Arc::new(UserObject { kind: Kind::Desktop, name: "Default" })
    }
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// `GetUserObjectInformationW` 要的那一类放进去的字节；不认识的类是 `None`。
    /// - UOI_NAME、UOI_TYPE：UTF-16 连末尾的 0（字节数连 0 一起算，Wine 是这样，线索；真 Windows 的窗口题只看了名字）。
    ///   类型名照文档：WindowStation、Desktop。
    /// - UOI_FLAGS：USEROBJECTFLAGS（fInherit、fReserved、dwFlags 各 4 个字节）。窗口站看得见，dwFlags 是 WSF_VISIBLE
    ///   （Window/station_visible）；桌面的 dwFlags 没问过，先是 0；能不能继承先一律不能。
    pub fn information(&self, index: u32) -> Option<Vec<u8>> {
        let text = |text: &str| text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        match index {
            UOI_NAME => Some(text(self.name)),
            UOI_TYPE => Some(text(match self.kind {
                Kind::WindowStation => "WindowStation",
                Kind::Desktop => "Desktop",
            })),
            UOI_FLAGS => {
                let flags = if self.kind == Kind::WindowStation { WSF_VISIBLE } else { 0 };
                Some([0u32, 0, flags].iter().flat_map(|v| v.to_le_bytes()).collect())
            }
            _ => None,
        }
    }
}
