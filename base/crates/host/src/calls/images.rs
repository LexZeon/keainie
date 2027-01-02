// SPDX-License-Identifier: LGPL-2.1-or-later
//! 图像组件交来的图由 Mac 的 ImageIO 解（[`base_nt::images`]、[`crate::cocoa::images`]）。
use super::*;
use base_nt::images::{self, What};

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// `NtPowerInformation` 的 [`images::NUMBER`]：问的那一份、它多大、放答案的地方、它多大。
    /// 读不懂的图答 C000007B（文件坏了或者系统不认）
    pub(super) fn decode_image(&self, a: &Arguments) -> Status {
        let (out, room) = (a.get(3), u64::from(a.get(4) as u32));
        let mut bytes = [0; images::ASKED];
        if a.get(2) as u32 as usize != images::ASKED || !self.memory.read(a.get(1), &mut bytes) {
            return Status::INVALID_PARAMETER;
        }
        let Some(ask) = images::read(&bytes) else { return Status::INVALID_PARAMETER };
        if ask.what == What::Ready {
            return Status::SUCCESS;
        }
        let mut file = vec![0; ask.size as usize];
        if !self.memory.read(ask.data, &mut file) {
            return Status::ACCESS_VIOLATION;
        }
        let Some(image) = crate::cocoa::images::open(&file, ask.frame, ask.turn) else {
            return Status::INVALID_IMAGE_FORMAT;
        };
        let answer = match ask.what {
            What::Ready => None,
            What::Shown => {
                Some(images::shown(image.frames, (image.width, image.height), image.alpha, image.profile).to_vec())
            }
            What::Profile => image.profile(),
            // 先对大小再解：程序给的地方不对就不白解一回
            What::Pixels if room != u64::from(image.width) * u64::from(image.height) * 4 => None,
            What::Pixels => image.pixels(),
        };
        match answer {
            Some(answer) if answer.len() as u64 == room => match self.memory.write(out, &answer) {
                true => Status::SUCCESS,
                false => Status::ACCESS_VIOLATION,
            },
            _ => Status::INVALID_PARAMETER,
        }
    }
}
