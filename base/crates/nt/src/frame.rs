// SPDX-License-Identifier: MIT
//! 程序用 DwmSetWindowAttribute 说的那几样（文档「DWMWINDOWATTRIBUTE」），窗口记着、要照着办的：
//! 标题栏用不用深色、藏不藏起来、边框让不让系统画、有没有自己的缩略图。
//! 哪个号认多大的数、设完问回来是什么，照真 Windows 2022、2025 和 32 位的 tools/nt-answers/twenty/dwmattr.c；
//! 两版不一样的照 2022（33 号起的是 Windows 11 才有，底座报的是 19045）。

/// 边框由谁画；标题栏要不要深色（20 号以前叫 19 号，是同一样东西）；藏起来；有自己的缩略图
pub const NCRENDERING_POLICY: u32 = 2;
pub const CLOAK: u32 = 13;
pub const HAS_ICONIC_BITMAP: u32 = 10;
pub const DARK_BEFORE: u32 = 19;
pub const DARK: u32 = 20;
/// 缩略图别再变；后两样 dwmapi 没有号，只有 SetWindowCompositionAttribute 说得到（第 24、25 号，考题 twenty/wca.c）：
/// 录屏别录、画面慢点换。都只记着，问回来照说的答
pub const FREEZE: u32 = 15;
pub const OUT_OF_RECORDING: u32 = 0x80;
pub const PASSIVE: u32 = 0x81;
/// 只能问的：边框是不是系统画的、藏没藏
pub const NCRENDERING_ENABLED: u32 = 1;
pub const CLOAKED: u32 = 14;

/// 问「藏没藏」的答案：程序自己藏的；顶层窗口藏了，里头的子窗口跟着看不见
const CLOAKED_APP: u32 = 1;
const CLOAKED_INHERITED: u32 = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    /// 说了边框别让系统画
    pub unframed: bool,
    /// 标题栏用不用深色；没说过的跟着系统
    pub dark: Option<bool>,
    /// 藏起来：照样算看得见、能激活、收得到键盘，只是屏幕上没有、点不到
    pub cloaked: bool,
    pub iconic: bool,
    pub frozen: bool,
    pub unrecorded: bool,
    pub passive: bool,
}

impl Frame {
    /// 设了 `attribute` 以后的样子；记不记都一样的号原样答
    pub fn with(self, attribute: u32, value: u32) -> Frame {
        match attribute {
            // 0 是照样式、2 是一律画，别的（连没有的数）都是不画
            NCRENDERING_POLICY => Frame { unframed: !matches!(value, 0 | 2), ..self },
            CLOAK => Frame { cloaked: value != 0, ..self },
            HAS_ICONIC_BITMAP => Frame { iconic: value != 0, ..self },
            FREEZE => Frame { frozen: value != 0, ..self },
            OUT_OF_RECORDING => Frame { unrecorded: value != 0, ..self },
            PASSIVE => Frame { passive: value != 0, ..self },
            DARK_BEFORE | DARK => Frame { dark: Some(value != 0), ..self },
            _ => self,
        }
    }

    /// 顶层窗口自己的答案；`titled`：有标题栏
    pub fn answer(self, attribute: u32, titled: bool) -> u32 {
        match attribute {
            NCRENDERING_ENABLED => u32::from(titled && !self.unframed),
            CLOAKED => cloaked(self.cloaked, false),
            HAS_ICONIC_BITMAP => u32::from(self.iconic),
            FREEZE => u32::from(self.frozen),
            OUT_OF_RECORDING => u32::from(self.unrecorded),
            PASSIVE => u32::from(self.passive),
            DARK_BEFORE | DARK => u32::from(self.dark == Some(true)),
            _ => 0,
        }
    }
}

/// `top`：顶层窗口藏没藏；`child`：问的是它里头的子窗口
pub fn cloaked(top: bool, child: bool) -> u32 {
    match (top, child) {
        (false, _) => 0,
        (true, false) => CLOAKED_APP,
        (true, true) => CLOAKED_APP | CLOAKED_INHERITED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真 Windows 的 twenty/dwmattr.c 的 values、cloak、cloak2
    #[test]
    fn what_was_told_comes_back() {
        let plain = Frame::default();
        for (value, enabled) in [(0, 1), (1, 0), (2, 1), (3, 0), (4, 0), (0x100, 0), (u32::MAX, 0)] {
            assert_eq!(plain.with(NCRENDERING_POLICY, value).answer(NCRENDERING_ENABLED, true), enabled, "{value}");
            assert_eq!(plain.with(NCRENDERING_POLICY, value).answer(NCRENDERING_ENABLED, false), 0);
            assert_eq!(plain.with(DARK, value).answer(DARK_BEFORE, true), u32::from(value != 0));
            assert_eq!(plain.with(DARK_BEFORE, value).answer(DARK, true), u32::from(value != 0));
        }
        assert_eq!(plain.dark, None);
        assert_eq!(plain.with(CLOAK, 7).answer(CLOAKED, true), 1);
        assert_eq!((cloaked(true, true), cloaked(false, true)), (5, 0));
        assert_eq!(plain.with(3, 1), plain);
        for attribute in [FREEZE, OUT_OF_RECORDING, PASSIVE] {
            assert_eq!((plain.with(attribute, 1).answer(attribute, true), plain.answer(attribute, true)), (1, 0));
        }
    }
}
