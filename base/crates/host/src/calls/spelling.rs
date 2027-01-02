// SPDX-License-Identifier: LGPL-2.1-or-later
//! 程序问的拼写由 Mac 的词典答（[`base_nt::spelling`]、[`crate::cocoa::spelling`]）。
use super::*;
use crate::cocoa::spelling as mac;
use base_nt::spelling::{self, What, ASKED};

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// `NtPowerInformation` 的 [`base_nt::spelling::NUMBER`]。答案头四个字节是后头有多少，装不下答 80000005 和要多少
    pub(super) fn spelling(&self, a: &Arguments) -> Status {
        let (out, room) = (a.get(3), a.get(4) as u32 as usize);
        let mut bytes = [0; ASKED];
        if a.get(2) as u32 as usize != ASKED || room < 4 || !self.memory.read(a.get(1), &mut bytes) {
            return Status::INVALID_PARAMETER;
        }
        let Some(ask) = spelling::read(&bytes) else { return Status::INVALID_PARAMETER };
        let mut text = vec![0; ask.size as usize];
        if !text.is_empty() && !self.memory.read(ask.data, &mut text) {
            return Status::ACCESS_VIOLATION;
        }
        let text: Vec<u16> = text.as_chunks().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
        let answer = if ask.what == What::Languages {
            let all: Vec<Vec<u16>> =
                mac::languages().iter().filter_map(|m| spelling::tag(m)).map(|t| t.encode_utf16().collect()).collect();
            spelling::strings(all.iter().map(Vec::as_slice))
        } else {
            let Some(language) = spelling::dictionary(&ask.language, mac::languages()) else {
                return Status::NOT_FOUND;
            };
            if ask.what == What::Check {
                let (words, shown) = spelling::words(&text, language.starts_with("en"));
                let wrong = if words.is_empty() { Vec::new() } else { mac::wrong(shown, language) };
                spelling::checked(&words, &wrong)
            } else {
                let guesses = if text.is_empty() { Vec::new() } else { mac::guesses(text, language) };
                spelling::strings(guesses.iter().map(Vec::as_slice))
            }
        };
        self.give_counted(out, room, answer)
    }

    /// 头四个字节写后头有多少，装得下才写
    pub(super) fn give_counted(&self, out: u64, room: usize, answer: Vec<u8>) -> Status {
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
