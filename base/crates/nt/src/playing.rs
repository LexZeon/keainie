// SPDX-License-Identifier: MIT
//! 正在放的是什么（文档「SystemMediaTransportControls」）：库把显示的东西整份交过来，宿主摆进 Mac 的「正在播放」。
//! 交法是底座自己定的：`NtPowerInformation` 的 [`NUMBER`]，一块 [`HEAD`] 字节的头，后面跟歌名、歌手、专辑（UTF-16）和封面。
//! 库那一头在 `dlls/windows.media.mediacontrol/main.c` 的 `struct shown`，两种位数一样宽。

/// `NtPowerInformation` 里底座自己的号（「DEMK」）
pub const NUMBER: u32 = 0x4b4d_4544;
const HEAD: usize = 64;
/// 一段字最多这么长，封面最多这么大：再多的不是给人看的
const TEXT: u32 = 4096;
const PICTURE: u32 = 16 << 20;

/// 文档「MediaPlaybackStatus」
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Closed,
    Changing,
    Stopped,
    Playing,
    Paused,
}

/// 播放器说自己接得了的几样（[`Shown::can`] 的位，次序同文档「SystemMediaTransportControls」的属性）
pub const PLAY: u32 = 1;
pub const STOP: u32 = 1 << 1;
pub const PAUSE: u32 = 1 << 2;
pub const PREVIOUS: u32 = 1 << 6;
pub const NEXT: u32 = 1 << 7;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    /// 收按键的窗口（那个库自己开的，只收消息）
    pub listener: u32,
    pub status: Status,
    pub enabled: bool,
    pub can: u32,
    /// 有人登记了「换到哪一秒」
    pub seeks: bool,
    pub rate: f64,
    /// 放到第几秒、一共几秒；没说过是 0
    pub at: f64,
    pub length: f64,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// 一张图的文件内容，没有就是空的
    pub picture: Vec<u8>,
}

/// 100 纳秒的个数（文档「TimeSpan」）换成秒；负的当 0
fn seconds(ticks: i64) -> f64 {
    ticks.max(0) as f64 / 1e7
}

/// 整份拆开。长度对不上、数不认得的答 None，什么都不变
pub fn read(bytes: &[u8]) -> Option<Shown> {
    let word = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let long = |at: usize| Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?));
    if word(0)? as usize != bytes.len() || bytes.len() < HEAD {
        return None;
    }
    let status = match word(8)? {
        0 => Status::Closed,
        1 => Status::Changing,
        2 => Status::Stopped,
        3 => Status::Playing,
        4 => Status::Paused,
        _ => return None,
    };
    let mut at = HEAD;
    let mut take = |size: usize| {
        let piece = bytes.get(at..at.checked_add(size)?)?;
        at += size;
        Some(piece)
    };
    let mut texts = [String::new(), String::new(), String::new()];
    for (i, text) in texts.iter_mut().enumerate() {
        let units: Vec<u16> =
            take(word(24 + i * 4)? as usize * 2)?.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        *text = String::from_utf16_lossy(&units[..units.len().min(TEXT as usize)]);
    }
    let size = word(36)?;
    let picture = take(size as usize)?;
    let rate = f64::from_bits(long(40)?);
    let [title, artist, album] = texts;
    Some(Shown {
        listener: word(4)?,
        status,
        enabled: word(12)? != 0,
        can: word(16)?,
        seeks: word(20)? != 0,
        rate: if rate.is_finite() { rate } else { 1.0 },
        at: seconds(long(48)? as i64),
        length: seconds(long(56)? as i64),
        title,
        artist,
        album,
        picture: if size > PICTURE { Vec::new() } else { picture.to_vec() },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(status: u32, texts: [&str; 3], picture: &[u8], times: (i64, i64)) -> Vec<u8> {
        let wide = texts.map(|t| t.encode_utf16().collect::<Vec<_>>());
        let mut b = Vec::new();
        for n in [0, 0x1_0042, status, 1, PLAY | PAUSE | NEXT, 1] {
            b.extend_from_slice(&u32::to_le_bytes(n));
        }
        for w in &wide {
            b.extend_from_slice(&(w.len() as u32).to_le_bytes());
        }
        b.extend_from_slice(&(picture.len() as u32).to_le_bytes());
        b.extend_from_slice(&1.5f64.to_le_bytes());
        b.extend_from_slice(&times.0.to_le_bytes());
        b.extend_from_slice(&times.1.to_le_bytes());
        for w in &wide {
            b.extend(w.iter().flat_map(|u| u.to_le_bytes()));
        }
        b.extend_from_slice(picture);
        let size = b.len() as u32;
        b[..4].copy_from_slice(&size.to_le_bytes());
        b
    }

    #[test]
    fn a_whole_piece_comes_apart() {
        let shown = read(&piece(3, ["月光", "Singer", ""], b"\x89PNG", (25_000_000, 1_800_000_000))).unwrap();
        assert_eq!((shown.listener, shown.status, shown.enabled, shown.seeks), (0x1_0042, Status::Playing, true, true));
        assert_eq!((shown.title.as_str(), shown.artist.as_str(), shown.album.as_str()), ("月光", "Singer", ""));
        assert_eq!((shown.rate, shown.at, shown.length), (1.5, 2.5, 180.0));
        assert_eq!(shown.picture, b"\x89PNG");
        assert_eq!(shown.can & (PLAY | STOP | PAUSE | PREVIOUS | NEXT), PLAY | PAUSE | NEXT);
    }

    #[test]
    fn a_wrong_piece_changes_nothing() {
        let good = piece(4, ["a", "b", "c"], b"", (-5, 0));
        assert_eq!(read(&good).unwrap().at, 0.0);
        assert!(read(&good[..good.len() - 1]).is_none());
        assert!(read(&piece(5, ["", "", ""], b"", (0, 0))).is_none());
        // 说有三十亿个字，后面没有
        let mut long = good.clone();
        long[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(read(&long).is_none());
        assert!(read(&[]).is_none());
    }
}
