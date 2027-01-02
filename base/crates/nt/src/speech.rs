// SPDX-License-Identifier: LGPL-2.1-or-later
//! 朗读：Windows 那两套（SAPI、`Windows.Media.SpeechSynthesis`）交来要念的，Mac 合成（[`AVSpeechSynthesizer`]，只进内存）。
//! 库那头是 `dlls/sapi/reading.h`。走 `NtPowerInformation`，号是底座自己的，真 Windows 没有；两种位数的程序交来的一样宽。
//!
//! 交来的一份（[`Say`]）是一串小段：字、停顿、书签，各带自己的语速、音高、音量。拼成一份 SSML 交给 Mac
//! （W3C 的 Speech Synthesis Markup Language 1.1）；Mac 说「念到第几个字」说的是 SSML 里的位置，照 [`Script::words`] 换回原文的。
//!
//! [`AVSpeechSynthesizer`]: https://developer.apple.com/documentation/avfaudio/avspeechsynthesizer

/// `NtPowerInformation` 的号
pub const NUMBER: u32 = 0x4b53_5045;
/// [`Ask`] 多大
pub const ASKED: usize = 32;
/// 一回最多交多少来念
pub const MAX_TEXT: u32 = 16 << 20;

/// 问什么
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// 有哪些嗓子
    Voices,
    /// 开始念，答个号
    Start,
    /// 接着给，没有就等一会儿
    Next,
    /// 不念了
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ask {
    pub what: What,
    /// [`What::Start`] 答的号
    pub id: u32,
    /// 最多等几毫秒
    pub wait: u32,
    /// [`Say`] 在程序的哪、多大
    pub data: u64,
    pub size: u32,
}

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

pub fn read(bytes: &[u8; ASKED]) -> Option<Ask> {
    let part = |at| word(bytes, at).unwrap_or(0);
    let what = match part(0) {
        0 => What::Voices,
        1 => What::Start,
        2 => What::Next,
        3 => What::Stop,
        _ => return None,
    };
    let data = u64::from(part(16)) | u64::from(part(20)) << 32;
    (part(24) <= MAX_TEXT).then_some(Ask { what, id: part(4), wait: part(8).min(1000), data, size: part(24) })
}

/// Mac 的一个嗓子
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Voice {
    /// 「com.apple.voice.compact.en-US.Samantha」
    pub id: String,
    pub name: String,
    /// 「en-US」
    pub language: String,
    /// 0 没说，1 男，2 女（`AVSpeechSynthesisVoiceGender`）
    pub gender: u32,
    /// 1 一般，2、3 是用户另外下的好的
    pub quality: u32,
    /// 逗乐的那些（`AVSpeechSynthesisVoiceTraitIsNoveltyVoice`）、用户自己录的声音
    pub odd: bool,
    /// 这门语言 Mac 自己会挑这把
    pub usual: bool,
}

/// 摆给 Windows 程序看的：一台 Mac 上有一百八十个，多半是逗乐的、机器腔的，真 Windows 一种语言只有几个。
/// 留下说得出男女的；一种语言一个都不剩时留头一个。程序头一个拿到的是用户那种语言里
/// Mac 自己会挑的那把：老的那几把（Fred 一类）不报句子和书签，不能当头一把
pub fn offered(all: Vec<Voice>, language: &str) -> Vec<Voice> {
    let plain: Vec<Voice> = all.into_iter().filter(|v| !v.odd && !v.language.is_empty()).collect();
    let mut kept: Vec<Voice> = Vec::new();
    for v in &plain {
        let alone = !plain.iter().any(|o| o.language == v.language && o.gender != 0);
        if v.gender != 0 || (alone && !kept.iter().any(|k| k.language == v.language)) {
            kept.push(v.clone());
        }
    }
    let base = |l: &str| l.split('-').next().unwrap_or("").to_ascii_lowercase();
    // 同样近的时候先英文：真 Windows 哪种语言的都带着它
    let far = |v: &Voice| match &v.language {
        l if l.eq_ignore_ascii_case(language) => 0,
        l if base(l) == base(language) => 1,
        l if l == "en-US" => 2,
        _ => 3,
    };
    kept.sort_by(|a, b| {
        (far(a), &a.language, !a.usual, std::cmp::Reverse(a.quality), &a.name).cmp(&(
            far(b),
            &b.language,
            !b.usual,
            std::cmp::Reverse(b.quality),
            &b.name,
        ))
    });
    kept
}

/// 嗓子的单子照库那头读的样子排：一个接一个，每样前头是长度（几个 UTF-16），后头补到四个字节
pub fn voices(list: &[Voice]) -> Vec<u8> {
    let mut out = (list.len() as u32).to_le_bytes().to_vec();
    for v in list {
        out.extend(v.gender.to_le_bytes());
        out.extend(v.quality.to_le_bytes());
        for text in [&v.id, &v.name, &v.language] {
            put_text(&mut out, &text.encode_utf16().collect::<Vec<_>>());
        }
    }
    out
}

fn put_text(out: &mut Vec<u8>, text: &[u16]) {
    out.extend((text.len() as u32).to_le_bytes());
    out.extend(text.iter().flat_map(|c| c.to_le_bytes()));
    out.resize(out.len().next_multiple_of(4), 0);
}

/// 一小段是什么
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    /// 停 [`Piece::pause`] 毫秒
    Silence,
    /// 书签，名字在 [`Piece::text`]
    Bookmark,
    /// 程序自己写的整份 SSML，一个字不动地交过去
    Ssml,
    /// 一个一个字母地念
    Spell,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub kind: Kind,
    /// 这段字在程序那份原文里从第几个开始
    pub from: u32,
    pub pause: u32,
    /// 百分之几：100 是平常
    pub speed: u32,
    pub pitch: u32,
    pub volume: u32,
    pub stressed: bool,
    pub text: Vec<u16>,
}

/// 交来要念的
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Say {
    /// 要的采样率
    pub rate: u32,
    pub voice: String,
    pub pieces: Vec<Piece>,
}

/// 读库那头的 `struct say`
pub fn say(bytes: &[u8]) -> Option<Say> {
    let text = |at: usize, length: usize| -> Option<(Vec<u16>, usize)> {
        let end = at.checked_add(length.checked_mul(2)?)?;
        let units = bytes.get(at..end)?.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
        Some((units, end.next_multiple_of(4)))
    };
    let (rate, count) = (word(bytes, 0)?, word(bytes, 4)?);
    let (voice, mut at) = text(12, word(bytes, 8)? as usize)?;
    let mut pieces = Vec::new();
    for _ in 0..count {
        let part = |n: usize| word(bytes, at + n * 4);
        let kind = match part(0)? {
            0 => Kind::Text,
            1 => Kind::Silence,
            2 => Kind::Bookmark,
            3 => Kind::Ssml,
            4 => Kind::Spell,
            _ => return None,
        };
        let (units, after) = text(at + 32, part(7)? as usize)?;
        pieces.push(Piece {
            kind,
            from: part(1)?,
            pause: part(2)?.min(60_000),
            speed: part(3)?.clamp(10, 1000),
            pitch: part(4)?.clamp(10, 400),
            volume: part(5)?.min(100),
            stressed: part(6)? != 0,
            text: units,
        });
        at = after;
    }
    (8000..=48000).contains(&rate).then_some(Say { rate, voice: String::from_utf16_lossy(&voice), pieces })
}

/// 说得出口的一个字：SSML 里在哪，原文里从哪到哪
#[derive(Clone, Copy)]
struct Letter {
    ssml: u32,
    c: u16,
    from: u32,
    to: u32,
    /// 一个字母一个字母地念
    spelled: bool,
}

/// 段落和句子的标签那里：不是字，可一句到这儿为止
const BREAK: u16 = 0x2029;

/// 交给 Mac 的 SSML，和它的每一个字是原文的哪一个、哪些字是一句。句子不听 Mac 的：它的老嗓子不报，
/// 新嗓子碰到停顿、重读就当成另一句；真 Windows 一句就是一句，不管中间夹着什么标签
pub struct Script {
    pub ssml: Vec<u16>,
    letters: Vec<Letter>,
    /// 一句是哪几个字（`letters` 里的头和尾），头尾不带空白
    sentences: Vec<(usize, usize)>,
}

fn is_blank(c: u16) -> bool {
    char::from_u32(u32::from(c)).is_some_and(char::is_whitespace)
}

/// 半个字（表情）也算字
fn is_letter(c: u16) -> bool {
    char::from_u32(u32::from(c)).is_none_or(char::is_alphanumeric)
}

/// 念出来没有声音的标点
fn is_silent(c: u16) -> bool {
    char::from_u32(u32::from(c)).is_some_and(|c| ".,;:!?\"'()[]{}-…—–“”‘’「」『』《》（）。，、；：！？".contains(c))
}

impl Script {
    /// `sentences` 把一段字分成句，答每一句从哪到哪
    pub fn new(say: &Say, sentences: impl Fn(&[u16]) -> Vec<(usize, usize)>) -> Script {
        let mut script = Script { ssml: Vec::new(), letters: Vec::new(), sentences: Vec::new() };
        if let [Piece { kind: Kind::Ssml, text, .. }] = say.pieces.as_slice() {
            script.ssml.clone_from(text);
            script.letters = letters_of(text);
        } else {
            script.write(&say.pieces);
        }
        let text: Vec<u16> = script.letters.iter().map(|l| l.c).collect();
        for (mut a, b) in sentences(&text) {
            let mut b = b.min(text.len());
            while a < b && is_blank(text[a]) {
                a += 1;
            }
            while b > a && is_blank(text[b - 1]) {
                b -= 1;
            }
            if a < b {
                script.sentences.push((a, b));
            }
        }
        script
    }

    fn write(&mut self, pieces: &[Piece]) {
        self.add("<speak version=\"1.0\" xmlns=\"http://www.w3.org/2001/10/synthesis\">");
        for p in pieces {
            match p.kind {
                Kind::Silence => self.add(&format!("<break time=\"{}ms\"/>", p.pause)),
                Kind::Bookmark => {
                    self.add("<mark name=\"");
                    self.escape(&p.text, None, false);
                    self.add("\"/>");
                }
                Kind::Ssml => {}
                Kind::Text | Kind::Spell => {
                    let mut ends = Vec::new();
                    if (p.speed, p.pitch, p.volume) != (100, 100, 100) {
                        self.add("<prosody");
                        if p.speed != 100 {
                            self.add(&format!(" rate=\"{}%\"", p.speed));
                        }
                        if p.pitch != 100 {
                            self.add(&format!(" pitch=\"{:+}%\"", i64::from(p.pitch) - 100));
                        }
                        if p.volume != 100 {
                            self.add(&format!(" volume=\"{}\"", p.volume));
                        }
                        self.add(">");
                        ends.push("</prosody>");
                    }
                    if p.stressed {
                        self.add("<emphasis level=\"strong\">");
                        ends.push("</emphasis>");
                    }
                    if p.kind == Kind::Spell {
                        self.add("<say-as interpret-as=\"characters\">");
                        ends.push("</say-as>");
                    }
                    self.escape(&p.text, Some(p.from), p.kind == Kind::Spell);
                    ends.iter().rev().for_each(|e| self.add(e));
                }
            }
        }
        self.add("</speak>");
    }

    fn add(&mut self, text: &str) {
        self.ssml.extend(text.encode_utf16());
    }

    fn escape(&mut self, text: &[u16], from: Option<u32>, spelled: bool) {
        for (n, &c) in text.iter().enumerate() {
            if let Some(from) = from {
                let from = from + n as u32;
                self.letters.push(Letter { ssml: self.ssml.len() as u32, c, from, to: from + 1, spelled });
            }
            match char::from_u32(u32::from(c)) {
                Some('&') => self.add("&amp;"),
                Some('<') => self.add("&lt;"),
                Some('>') => self.add("&gt;"),
                Some('"') => self.add("&quot;"),
                // XML 1.0 里不许有的字
                Some('\0'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}'..) => self.add(" "),
                _ => self.ssml.push(c),
            }
        }
    }

    /// 一点声音都不会有。Mac 碰到这种的从不说念完了，不能等它
    pub fn is_silent(&self) -> bool {
        self.letters.iter().all(|l| is_blank(l.c)) && !String::from_utf16_lossy(&self.ssml).contains("<break")
    }

    /// Mac 说念到了 SSML 的这一段：原文里的哪几个词（从哪开始、几个字、在第几句）。它有时把几个词当一个
    /// （「1 < 2」）、把句号另当一个；真 Windows 的词不含空白和两头的标点，念得出来的符号（&）自己算一个
    pub fn words(&self, from: u32, length: u32) -> Vec<(u32, u32, Option<usize>)> {
        let first = self.letters.partition_point(|l| l.ssml < from);
        let end = self.letters.partition_point(|l| l.ssml < from.saturating_add(length));
        let mut found = Vec::new();
        let mut take = |mut a: usize, mut b: usize| {
            let letters = &self.letters;
            while a < b && !is_letter(letters[a].c) {
                a += 1;
            }
            while b > a && !is_letter(letters[b - 1].c) {
                b -= 1;
            }
            if a < b {
                found.push((a, b));
            }
        };
        let mut a = first;
        for (n, letter) in self.letters.iter().enumerate().take(end).skip(first) {
            if is_blank(letter.c) || letter.spelled {
                take(a, n);
                a = n + usize::from(!letter.spelled);
            }
        }
        take(a, end);
        if found.is_empty() && first < end && !self.letters[first..end].iter().all(|l| is_blank(l.c) || is_silent(l.c))
        {
            found.push((first, end));
        }
        let sentence = |at: usize| {
            let n = self.sentences.partition_point(|(a, _)| *a <= at);
            n.checked_sub(1).filter(|n| at < self.sentences[*n].1)
        };
        found.into_iter().map(|(a, b)| (self.letters[a].from, self.span(a, b), sentence(a))).collect()
    }

    fn span(&self, a: usize, b: usize) -> u32 {
        self.letters[b - 1].to.saturating_sub(self.letters[a].from)
    }

    /// 第几句：原文里从哪开始、几个字
    pub fn sentence(&self, n: usize) -> (u32, u32) {
        let (a, b) = self.sentences[n];
        (self.letters[a].from, self.span(a, b))
    }
}

/// SSML 里标签外头的字；写成 `&amp;` 的算一个。不是好好的 XML 也不要紧，Mac 会说不收
fn letters_of(ssml: &[u16]) -> Vec<Letter> {
    let mut letters = Vec::new();
    let mut at = 0;
    let find = |from: usize, c: char| ssml[from..].iter().position(|&u| u == c as u16).map(|n| from + n);
    while at < ssml.len() {
        let mut letter = Letter { ssml: at as u32, c: ssml[at], from: at as u32, to: at as u32 + 1, spelled: false };
        let text = |a: usize, b: usize| String::from_utf16_lossy(&ssml[a..b.min(ssml.len())]);
        if ssml[at] == u16::from(b'<') {
            let end = if text(at, at + 4) == "<!--" {
                (at + 4..ssml.len()).find(|&n| text(n, n + 3) == "-->").map(|n| n + 2)
            } else {
                // 引号里的 > 不算
                let mut quote = None;
                (at + 1..ssml.len()).find(|&n| {
                    let c = ssml[n];
                    match quote {
                        Some(q) if q == c => quote = None,
                        None if c == u16::from(b'"') || c == u16::from(b'\'') => quote = Some(c),
                        _ => return quote.is_none() && c == u16::from(b'>'),
                    }
                    false
                })
            };
            let Some(end) = end else { break };
            let tag = text(at + 1, end.min(at + 12));
            let name = tag.trim_start_matches('/').split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or("");
            if matches!(name, "p" | "s" | "paragraph" | "sentence") {
                letters.push(Letter { c: BREAK, to: at as u32, ..letter });
            }
            at = end + 1;
            continue;
        }
        if ssml[at] == u16::from(b'&') {
            if let Some(end) = find(at, ';').filter(|end| end - at <= 10) {
                let name = text(at + 1, end);
                let number = match name.strip_prefix('#') {
                    Some(n) => match n.strip_prefix(['x', 'X']) {
                        Some(n) => u32::from_str_radix(n, 16).ok(),
                        None => n.parse().ok(),
                    },
                    None => [("amp", '&'), ("lt", '<'), ("gt", '>'), ("quot", '"'), ("apos", '\'')]
                        .iter()
                        .find(|(n, _)| *n == name)
                        .map(|(_, c)| *c as u32),
                };
                if let Some(c) = number {
                    letter.c = u16::try_from(c).unwrap_or(0xd800);
                    letter.to = end as u32 + 1;
                    at = end;
                }
            }
        }
        letters.push(letter);
        at += 1;
    }
    letters
}

/// 交回去的一条一条：哪种、多少字节，然后是它自己的。字节数都是四的倍数
#[derive(Clone, Debug, PartialEq)]
pub enum Record {
    /// 念完了；false 是没念成
    End(bool),
    /// 16 位单声道
    Sound(Vec<i16>),
    /// 第几个采样处，原文的哪一段
    Word(u32, u32, u32),
    Sentence(u32, u32, u32),
    Bookmark(u32, Vec<u16>),
}

impl Record {
    pub fn bytes(&self) -> Vec<u8> {
        let (kind, mut body): (u32, Vec<u8>) = match self {
            Record::End(done) => (0, u32::from(*done).to_le_bytes().to_vec()),
            Record::Sound(samples) => (1, samples.iter().flat_map(|s| s.to_le_bytes()).collect()),
            Record::Word(at, from, length) => (2, [at, from, length].iter().flat_map(|n| n.to_le_bytes()).collect()),
            Record::Sentence(at, from, length) => {
                (3, [at, from, length].iter().flat_map(|n| n.to_le_bytes()).collect())
            }
            Record::Bookmark(at, name) => {
                let mut body = at.to_le_bytes().to_vec();
                put_text(&mut body, name);
                (4, body)
            }
        };
        // 声音要一格一格地数，少的那半格用真的长度说
        let size = body.len() as u32;
        body.resize(body.len().next_multiple_of(4), 0);
        [&kind.to_le_bytes(), &size.to_le_bytes(), body.as_slice()].concat()
    }
}

/// 换采样率：Mac 给 22050 赫的小数，程序要 16000 的整数。带窗的 sinc，一边来一边出
pub struct Resampler {
    from: f64,
    to: f64,
    /// 还用得着的采样，头一个是第几个
    kept: Vec<f32>,
    first: u64,
    given: u64,
    ended: bool,
}
/// 一边看几个过零点
const LOBES: f64 = 12.0;

impl Resampler {
    pub fn new(from: f64, to: u32) -> Resampler {
        Resampler { from, to: f64::from(to), kept: Vec::new(), first: 0, given: 0, ended: false }
    }

    /// 来了一批，出这么多。`last` 是最后一批
    pub fn take(&mut self, samples: &[f32], last: bool) -> Vec<i16> {
        self.kept.extend_from_slice(samples);
        self.ended |= last;
        let whole = |v: f64| (v * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
        if self.from == self.to {
            return std::mem::take(&mut self.kept).into_iter().map(|v| whole(f64::from(v))).collect();
        }
        // 往低里换时先滤掉装不下的高音
        let cut = (self.to / self.from).min(1.0);
        let reach = LOBES / cut;
        let have = self.first + self.kept.len() as u64;
        let mut out = Vec::new();
        loop {
            let at = self.given as f64 * self.from / self.to;
            if at >= have as f64 || (!self.ended && at + reach >= have as f64) {
                break;
            }
            let (low, high) = ((at - reach).ceil().max(self.first as f64) as u64, ((at + reach) as u64 + 1).min(have));
            let (mut sum, mut weight) = (0.0, 0.0);
            for n in low..high {
                let x = (n as f64 - at) * cut;
                let pi = std::f64::consts::PI * x;
                let sinc = if x.abs() < 1e-9 { 1.0 } else { pi.sin() / pi };
                let w = sinc * (0.5 + 0.5 * (pi / LOBES).cos()).max(0.0);
                sum += w * f64::from(self.kept[(n - self.first) as usize]);
                weight += w;
            }
            out.push(whole(if weight.abs() > 1e-9 { sum / weight } else { 0.0 }));
            self.given += 1;
        }
        let next = (self.given as f64 * self.from / self.to - reach).floor().max(0.0) as u64;
        let gone = next.saturating_sub(self.first).min(self.kept.len() as u64);
        self.kept.drain(..gone as usize);
        self.first += gone;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice(id: &str, language: &str, gender: u32, quality: u32, odd: bool) -> Voice {
        Voice { id: id.into(), name: id.into(), language: language.into(), gender, quality, odd, usual: false }
    }

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    fn piece(kind: Kind, from: u32, text: &str) -> Piece {
        Piece { kind, from, pause: 0, speed: 100, pitch: 100, volume: 100, stressed: false, text: units(text) }
    }

    #[test]
    fn what_the_library_sends_is_read() {
        let mut bytes = [0; ASKED];
        assert_eq!(read(&bytes).unwrap().what, What::Voices);
        bytes[0] = 2;
        bytes[4] = 9;
        bytes[8..12].copy_from_slice(&5000u32.to_le_bytes());
        bytes[16..24].copy_from_slice(&0x1_2345_6789u64.to_le_bytes());
        bytes[24] = 3;
        assert_eq!(read(&bytes), Some(Ask { what: What::Next, id: 9, wait: 1000, data: 0x1_2345_6789, size: 3 }));
        bytes[0] = 4;
        assert_eq!(read(&bytes), None);
        bytes[0] = 1;
        bytes[24..28].copy_from_slice(&(MAX_TEXT + 1).to_le_bytes());
        assert_eq!(read(&bytes), None);
    }

    #[test]
    fn the_silly_voices_stay_home() {
        let all = vec![
            voice("Bells", "en-US", 0, 1, true),
            voice("Rocko", "en-US", 0, 1, false),
            voice("Samantha", "en-US", 2, 1, false),
            voice("Ava", "en-US", 2, 3, false),
            voice("Anna", "de-DE", 2, 1, false),
            voice("Daniel", "en-GB", 1, 1, false),
            voice("Flo", "fi-FI", 0, 1, false),
            voice("Eddy", "fi-FI", 0, 1, false),
        ];
        let names = |l: &str| offered(all.clone(), l).into_iter().map(|v| v.id).collect::<Vec<_>>();
        assert_eq!(names("en-GB"), ["Daniel", "Ava", "Samantha", "Anna", "Flo"]);
        // 没有那种语言的嗓子：先美国英文
        assert_eq!(names("xx-YY")[..2], ["Ava", "Samantha"]);
        // Mac 自己挑的那把在前头，好的也在它后头
        let mut all = all;
        all[2].usual = true;
        let first = offered(all.clone(), "en-US");
        assert_eq!((first[0].id.as_str(), first[1].id.as_str()), ("Samantha", "Ava"));
        all[2].usual = false;
        let blob = voices(&offered(all, "de-DE")[..1]);
        assert_eq!(blob[..20], [1, 0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 4, 0, 0, 0, b'A', 0, b'n', 0]);
        assert_eq!(blob.len() % 4, 0);
    }

    #[test]
    fn a_say_is_read_whole_or_not_at_all() {
        let mut bytes = Vec::new();
        for n in [16000u32, 2, 3] {
            bytes.extend(n.to_le_bytes());
        }
        bytes.extend(units("abc").iter().flat_map(|c| c.to_le_bytes()));
        bytes.extend([0, 0]);
        for n in [0u32, 7, 0, 200, 100, 50, 1, 1] {
            bytes.extend(n.to_le_bytes());
        }
        bytes.extend([b'x', 0, 0, 0]);
        for n in [1u32, 8, 300, 100, 100, 100, 0, 0] {
            bytes.extend(n.to_le_bytes());
        }
        let read = say(&bytes).unwrap();
        assert_eq!((read.rate, read.voice.as_str(), read.pieces.len()), (16000, "abc", 2));
        let first = &read.pieces[0];
        assert_eq!((first.kind, first.from, first.speed, first.volume), (Kind::Text, 7, 200, 50));
        assert!(first.stressed && first.text == units("x"));
        assert_eq!((read.pieces[1].kind, read.pieces[1].pause), (Kind::Silence, 300));
        for short in 0..bytes.len() {
            assert!(say(&bytes[..short]).is_none(), "{short}");
        }
        bytes[20] = 9;
        assert!(say(&bytes).is_none());
    }

    #[test]
    fn places_in_the_markup_are_places_in_the_text() {
        let mut fast = piece(Kind::Text, 10, "a & b, c");
        fast.speed = 200;
        fast.pitch = 80;
        let pieces = vec![fast, piece(Kind::Bookmark, 0, "q\"1"), piece(Kind::Text, 30, " end\u{1}.")];
        let script = Script::new(&Say { rate: 16000, voice: String::new(), pieces }, at_dots);
        let text = String::from_utf16(&script.ssml).unwrap();
        assert!(text.contains(
            "<prosody rate=\"200%\" pitch=\"-20%\">a &amp; b, c</prosody><mark name=\"q&quot;1\"/> end .</speak>"
        ));
        let find = |s: &str| text.find(s).unwrap() as u32;
        assert_eq!(script.words(find("a &amp;"), 1), [(10, 1, Some(0))]);
        // 两头的标点不算词的，念得出来的符号算；几个词当一个报来的拆开
        assert_eq!(script.words(find("b,"), 2), [(14, 1, Some(0))]);
        assert_eq!(script.words(find("&amp;"), 5), [(12, 1, Some(0))]);
        assert_eq!(script.words(find("a &amp;"), 9), [(10, 1, Some(0)), (14, 1, Some(0))]);
        assert_eq!(script.words(find(", c"), 1), []);
        assert_eq!(script.words(find("end"), 5), [(31, 3, Some(0))]);
        assert_eq!(script.words(text.len() as u32, 9), []);
        // 中间夹着书签，还是一句
        assert_eq!(script.sentence(0), (10, 26));

        let pieces = vec![piece(Kind::Spell, 7, "c2."), piece(Kind::Text, 20, " One. Two.")];
        let script = Script::new(&Say { rate: 16000, voice: String::new(), pieces }, at_dots);
        let at = String::from_utf16(&script.ssml).unwrap().find("c2").unwrap() as u32;
        assert_eq!(script.words(at, 3), [(7, 1, Some(0)), (8, 1, Some(0))]);
        let all = script.words(0, 1000);
        assert_eq!(all[2..], [(21, 3, Some(1)), (26, 3, Some(2))]);
        assert_eq!((script.sentence(1), script.sentence(2)), ((21, 4), (26, 4)));
        assert!(!script.is_silent());
        let quiet = |pieces| Script::new(&Say { rate: 16000, voice: String::new(), pieces }, at_dots).is_silent();
        assert!(quiet(vec![piece(Kind::Text, 0, " \r\n"), piece(Kind::Bookmark, 3, "b"), piece(Kind::Text, 9, "")]));
        assert!(!quiet(vec![piece(Kind::Silence, 0, "")]));
        assert!(quiet(vec![piece(Kind::Ssml, 0, "<speak><p/> </speak>")]));
    }

    /// 考这边用的分句：到句点为止，段落的标签那里也断
    fn at_dots(text: &[u16]) -> Vec<(usize, usize)> {
        let mut found = Vec::new();
        let mut from = 0;
        for (n, &c) in text.iter().enumerate() {
            if c == u16::from(b'.') || c == BREAK || n + 1 == text.len() {
                found.push((from, n + 1));
                from = n + 1;
            }
        }
        found
    }

    #[test]
    fn words_of_a_whole_document() {
        let text = "<speak a='>'><!-- <s> --><p>A &#x26; b</p><s>C&lt;d</s> &no; e</speak>";
        let whole = Say { rate: 16000, voice: String::new(), pieces: vec![piece(Kind::Ssml, 0, text)] };
        let script = Script::new(&whole, at_dots);
        assert_eq!(String::from_utf16(&script.ssml).unwrap(), text);
        let find = |s: &str| text.find(s).unwrap() as u32;
        let all = script.words(0, text.len() as u32);
        let places: Vec<_> = all.iter().map(|w| (w.0, w.1)).collect();
        assert_eq!(places, [(find("A"), 1), (find("b<"), 1), (find("C"), 6), (find("no;"), 2), (find("e</"), 1)]);
        assert_eq!(all.iter().map(|w| w.2).collect::<Vec<_>>(), [Some(0), Some(0), Some(1), Some(2), Some(2)]);
        assert_eq!(script.sentence(0), (find("A"), 10));
        for broken in ["<", "a<b", "&", "<!--", "&#;", "<a '>"] {
            letters_of(&units(broken));
        }
    }

    #[test]
    fn records_say_their_true_size() {
        let sound = Record::Sound(vec![1, -1, 2]).bytes();
        assert_eq!(sound, [1, 0, 0, 0, 6, 0, 0, 0, 1, 0, 255, 255, 2, 0, 0, 0]);
        assert_eq!(Record::End(true).bytes(), [0, 0, 0, 0, 4, 0, 0, 0, 1, 0, 0, 0]);
        assert_eq!(Record::Bookmark(5, units("ab")).bytes().len(), 20);
    }

    #[test]
    fn a_tone_keeps_its_pitch_and_its_length() {
        let tone = |rate: f64, n: usize| (std::f64::consts::TAU * 440.0 * n as f64 / rate).sin() * 0.5;
        let input: Vec<f32> = (0..22050).map(|n| tone(22050.0, n) as f32).collect();
        let mut way = Resampler::new(22050.0, 16000);
        let mut out = Vec::new();
        for part in input.chunks(256) {
            out.extend(way.take(part, false));
        }
        out.extend(way.take(&[], true));
        assert_eq!(out.len(), 16000);
        for (n, v) in out.iter().enumerate().take(15900).skip(100) {
            assert!((f64::from(*v) / 32767.0 - tone(16000.0, n)).abs() < 0.002, "{n}");
        }
        // 一样的采样率原样过去
        assert_eq!(Resampler::new(16000.0, 16000).take(&[0.5, -2.0], true), [16384, -32768]);
    }
}
