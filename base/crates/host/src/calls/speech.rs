// SPDX-License-Identifier: LGPL-2.1-or-later
//! 程序要念的由 Mac 合成（[`base_nt::speech`]、[`crate::cocoa::speech`]），一批一批地来要。
use super::*;
use crate::cocoa::speech::{self, Reading};
use base_nt::speech::{What, ASKED};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// 正在念的。号不重用：停了再来要的答「没有这个」
static READINGS: Mutex<Readings> = Mutex::new((0, Vec::new()));
/// 上一个给出去的号，和每一份
type Readings = (u32, Vec<(u32, Arc<Reading>)>);
/// 一个进程同时最多这么多
const MOST: usize = 64;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// `NtPowerInformation` 的 [`base_nt::speech::NUMBER`]。答案头四个字节是后头有多少，装不下答 80000005 和要多少
    pub(super) fn read_aloud(&self, a: &Arguments) -> Status {
        let (out, room) = (a.get(3), a.get(4) as u32 as usize);
        let mut bytes = [0; ASKED];
        if a.get(2) as u32 as usize != ASKED || room < 4 || !self.memory.read(a.get(1), &mut bytes) {
            return Status::INVALID_PARAMETER;
        }
        let Some(ask) = base_nt::speech::read(&bytes) else { return Status::INVALID_PARAMETER };
        let readings = || READINGS.lock().unwrap_or_else(PoisonError::into_inner);
        let find = |id| readings().1.iter().find(|r| r.0 == id).map(|r| r.1.clone());
        let answer = match ask.what {
            What::Voices => base_nt::speech::voices(speech::voices()),
            What::Start => {
                let mut text = vec![0; ask.size as usize];
                if !self.memory.read(ask.data, &mut text) {
                    return Status::ACCESS_VIOLATION;
                }
                let Some(say) = base_nt::speech::say(&text) else { return Status::INVALID_PARAMETER };
                if readings().1.len() >= MOST {
                    return Status::INSUFFICIENT_RESOURCES;
                }
                // 读不懂的 SSML
                let Some(reading) = speech::start(&say) else { return Status::DATA_ERROR };
                let mut all = readings();
                all.0 += 1;
                let id = all.0;
                all.1.push((id, reading));
                id.to_le_bytes().to_vec()
            }
            What::Next => {
                let Some(reading) = find(ask.id) else { return Status::NOT_FOUND };
                // 锁已经放了：等的时候别的照念
                reading.next(room.min(1 << 20) - 4, Duration::from_millis(u64::from(ask.wait)))
            }
            What::Stop => {
                let mut all = readings();
                let Some(at) = all.1.iter().position(|r| r.0 == ask.id) else { return Status::NOT_FOUND };
                let (_, reading) = all.1.remove(at);
                drop(all);
                reading.stop();
                Vec::new()
            }
        };
        let fits = answer.len() + 4 <= room;
        let mut given = (answer.len() as u32).to_le_bytes().to_vec();
        if fits {
            given.extend(answer);
        }
        match self.memory.write(out, &given) {
            true if fits => Status::SUCCESS,
            true => Status::BUFFER_OVERFLOW,
            false => Status::ACCESS_VIOLATION,
        }
    }
}
