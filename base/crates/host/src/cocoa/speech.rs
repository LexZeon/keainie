// SPDX-License-Identifier: LGPL-2.1-or-later
//! 用 Mac 自己的嗓子念（公开的 AVSpeechSynthesis.h，见 speech.m），只进内存、从不出声。
//! 框架要在主线程上起、在主线程的 run loop 里回叫；这边把来的攒成一条一条（[`Record`]），谁来要给谁。
use base_nt::speech::{offered, Kind, Record, Resampler, Say, Script, Voice};
use std::collections::VecDeque;
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr::null;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// speech.m 的 struct keainie_hear
#[repr(C)]
struct Hear {
    to: *const c_void,
    sound: extern "C" fn(*const c_void, *const f32, usize, f64),
    mark: extern "C" fn(*const c_void, u32, usize, usize, usize, *const u16, usize),
    gone: extern "C" fn(*const c_void),
}
type Each = extern "C" fn(*mut c_void, *const c_char, *const c_char, *const c_char, u32, u32, bool, bool);

unsafe extern "C" {
    fn keainie_voices(to: *mut c_void, each: Each);
    fn keainie_read(ssml: *const u16, length: usize, voice: *const c_char, hear: *const Hear) -> *mut c_void;
    fn keainie_read_end(reader: *mut c_void);
}

extern "C" fn one_voice(
    to: *mut c_void,
    id: *const c_char,
    name: *const c_char,
    language: *const c_char,
    gender: u32,
    quality: u32,
    odd: bool,
    usual: bool,
) {
    // 安全：to 是 voices() 里那份单子；三个字符串以 0 结尾，只在这一下里有效
    unsafe {
        let text = |p: *const c_char| CStr::from_ptr(p).to_string_lossy().into_owned();
        (*to.cast::<Vec<Voice>>()).push(Voice {
            id: text(id),
            name: text(name),
            language: text(language),
            gender,
            quality,
            odd,
            usual,
        });
    }
}

/// 摆给程序看的嗓子。问一回 Mac 要一百毫秒，一个进程只问一回
pub(crate) fn voices() -> &'static [Voice] {
    static VOICES: OnceLock<Vec<Voice>> = OnceLock::new();
    VOICES.get_or_init(|| {
        let mut all: Vec<Voice> = Vec::new();
        // 安全：回叫都在它回来以前
        unsafe { keainie_voices((&raw mut all).cast(), one_voice) };
        offered(all, crate::nls::own_locale_name().unwrap_or("en-US"))
    })
}

/// 来了还没要走的。要的人慢也不拦 Mac：它停不下来，只能攒
#[derive(Default)]
struct Heard {
    way: Option<Resampler>,
    rate: f64,
    records: VecDeque<Record>,
    /// 还没到那处声音的标记：它们早到一点，也不照次序来，到了那处再排好交
    marks: Vec<Mark>,
    /// 来了多少个采样，照 Mac 的采样率
    came: usize,
    /// 来了还没排进去的声音
    first: Vec<i16>,
    /// 说过头几句了
    told: usize,
    ended: bool,
    /// Mac 上一回有动静是什么时候
    last: Option<Instant>,
}

/// Mac 的一个标记：哪种（AVSpeechSynthesisMarkerMark：1 词，2 句，4 书签）、第几个采样处、SSML 里的哪一段、书签的名字
struct Mark {
    kind: u32,
    at: usize,
    from: usize,
    length: usize,
    name: Vec<u16>,
}

/// Mac 多久没动静就当它不会再来了
const GIVE_UP: Duration = Duration::from_secs(20);

/// 一回朗读
pub(crate) struct Reading {
    script: Script,
    /// 程序要的采样率
    rate: u32,
    heard: Mutex<Heard>,
    more: Condvar,
    reader: Mutex<Option<Reader>>,
}

/// speech.m 的 KeainieReader，只在主线程上碰
struct Reader(*mut c_void);
// 安全：只是个号，用它的都在主线程上
unsafe impl Send for Reader {}

impl Reading {
    fn heard(&self) -> MutexGuard<'_, Heard> {
        self.heard.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 声音到了这里：在它前头的标记都交。同一处的先书签后词，要开始一句的词前头先说那一句
    fn mark(&self, heard: &mut Heard, until: usize) {
        heard.marks.sort_by_key(|m| (m.at, m.kind != 4));
        let count = heard.marks.partition_point(|m| m.at < until);
        for mark in heard.marks.drain(..count).collect::<Vec<_>>() {
            let at = (mark.at as f64 * f64::from(self.rate) / heard.rate).round() as u32;
            if mark.kind == 4 {
                heard.records.push_back(Record::Bookmark(at, mark.name));
                continue;
            }
            for (from, length, sentence) in self.script.words(mark.from as u32, mark.length as u32) {
                if let Some(n) = sentence.filter(|n| *n >= heard.told) {
                    heard.told = n + 1;
                    let (from, length) = self.script.sentence(n);
                    heard.records.push_back(Record::Sentence(at, from, length));
                }
                heard.records.push_back(Record::Word(at, from, length));
            }
        }
    }

    /// 有的都给，装不下的下回给；一样都没有时等到来一样或者 `wait` 到。念完的那条以后一直是空的
    pub(crate) fn next(&self, room: usize, wait: Duration) -> Vec<u8> {
        let mut heard = self.heard();
        if heard.records.is_empty() && !heard.ended {
            heard = self
                .more
                .wait_timeout_while(heard, wait, |h| h.records.is_empty() && !h.ended)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        // 它合成比说话快好几倍，这么久一声不吭就是不会再来了；同步等着的程序不能跟着等一辈子
        if !heard.ended && heard.records.is_empty() && heard.last.get_or_insert_with(Instant::now).elapsed() > GIVE_UP {
            heard.records.push_back(Record::End(false));
            heard.ended = true;
        }
        let mut out = Vec::new();
        while let Some(record) = heard.records.pop_front() {
            let left = (room - out.len()) & !3;
            if let Record::Sound(mut samples) = record {
                // 一条的头八个字节
                let fits = left.saturating_sub(8) / 2;
                if fits < samples.len() {
                    let rest = samples.split_off(fits);
                    heard.records.push_front(Record::Sound(rest));
                    if fits > 0 {
                        out.extend(Record::Sound(samples).bytes());
                    }
                    break;
                }
                out.extend(Record::Sound(samples).bytes());
                continue;
            }
            let bytes = record.bytes();
            if bytes.len() > left {
                heard.records.push_front(record);
                break;
            }
            out.extend(bytes);
        }
        out
    }

    /// 不要了。Mac 那边和这边互相留着，得说一声才都放掉
    pub(crate) fn stop(&self) {
        let Some(reader) = self.reader.lock().unwrap_or_else(PoisonError::into_inner).take() else { return };
        crate::main_thread::later(move || {
            let Reader(given) = { reader };
            // 安全：keainie_read 答的，只还这一回，在主线程上
            unsafe { keainie_read_end(given) }
        });
    }
}

extern "C" fn sound(to: *const c_void, samples: *const f32, count: usize, rate: f64) {
    // 安全：to 是 start() 里交出去的那一份引用，gone 以前一直在；samples 有 count 个
    let (reading, samples) = unsafe {
        let samples = if count == 0 { &[] } else { std::slice::from_raw_parts(samples, count) };
        (&*to.cast::<Reading>(), samples)
    };
    let mut heard = reading.heard();
    if heard.ended {
        return;
    }
    if heard.way.is_none() && count > 0 {
        heard.rate = rate;
        heard.way = Some(Resampler::new(rate, reading.rate));
    }
    heard.came += count;
    heard.last = Some(Instant::now());
    let given = heard.way.as_mut().map(|w| w.take(samples, count == 0)).unwrap_or_default();
    heard.first.extend(given);
    // 头几个标记比头一小段声音晚到一步：开头的二十分之一秒先攒着
    if count > 0 && (heard.came as f64) < rate / 20.0 {
        return;
    }
    if heard.way.is_some() {
        let until = if count == 0 { usize::MAX } else { heard.came };
        reading.mark(&mut heard, until);
    }
    let given = std::mem::take(&mut heard.first);
    if !given.is_empty() {
        match heard.records.back_mut() {
            Some(Record::Sound(last)) => last.extend(given),
            _ => heard.records.push_back(Record::Sound(given)),
        }
    }
    if count == 0 {
        heard.records.push_back(Record::End(true));
        heard.ended = true;
    }
    drop(heard);
    reading.more.notify_all();
}

extern "C" fn mark(
    to: *const c_void,
    kind: u32,
    at: usize,
    from: usize,
    length: usize,
    name: *const u16,
    name_length: usize,
) {
    // 安全：同上；name 有 name_length 个
    let (reading, name) = unsafe {
        let name = if name_length == 0 { Vec::new() } else { std::slice::from_raw_parts(name, name_length).to_vec() };
        (&*to.cast::<Reading>(), name)
    };
    if kind == 1 || kind == 4 {
        reading.heard().marks.push(Mark { kind, at, from, length, name });
    }
}

extern "C" fn gone(to: *const c_void) {
    // 安全：start() 里交出去的那一份，只还这一回
    drop(unsafe { Arc::from_raw(to.cast::<Reading>()) });
}

/// CFRange
#[repr(C)]
struct Range {
    from: isize,
    length: isize,
}

// 用到才装：不念字的程序开起来不付 CoreFoundation 的时间（tests/main_thread.rs 看着）
crate::late::late! { c"/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation";
    fn CFStringCreateWithCharacters(allocator: *const c_void, chars: *const u16, count: isize) -> *const c_void;
    fn CFStringTokenizerCreate(
        allocator: *const c_void,
        string: *const c_void,
        range: Range,
        options: usize,
        locale: *const c_void,
    ) -> *const c_void;
    fn CFStringTokenizerAdvanceToNextToken(tokenizer: *const c_void) -> usize;
    fn CFStringTokenizerGetCurrentTokenRange(tokenizer: *const c_void) -> Range;
    fn CFRelease(object: *const c_void);
}

/// 照 Mac 自己的规矩分句（公开的 CFStringTokenizer）：从哪到哪
fn sentences(text: &[u16]) -> Vec<(usize, usize)> {
    /// kCFStringTokenizerUnitSentence
    const SENTENCE: usize = 1;
    let mut found = Vec::new();
    // 安全：CFStringCreateWithCharacters 抄走那么多个字；两样都只在建成以后用、用完各还一回
    unsafe {
        let string = CFStringCreateWithCharacters(null(), text.as_ptr(), text.len() as isize);
        if string.is_null() {
            return found;
        }
        let tokenizer =
            CFStringTokenizerCreate(null(), string, Range { from: 0, length: text.len() as isize }, SENTENCE, null());
        if !tokenizer.is_null() {
            while CFStringTokenizerAdvanceToNextToken(tokenizer) != 0 {
                let Range { from, length } = CFStringTokenizerGetCurrentTokenRange(tokenizer);
                found.push((from as usize, (from + length) as usize));
            }
            CFRelease(tokenizer);
        }
        CFRelease(string);
    }
    found
}

/// 开始念。SSML 读不懂、没有这个嗓子、主线程不在了答 None
pub(crate) fn start(say: &Say) -> Option<Arc<Reading>> {
    let voice = if say.voice.is_empty() { voices().first()?.id.as_str() } else { say.voice.as_str() };
    let voice = CString::new(voice).ok()?;
    let reading = Arc::new(Reading {
        script: Script::new(say, sentences),
        rate: say.rate,
        heard: Mutex::default(),
        more: Condvar::new(),
        reader: Mutex::new(None),
    });
    if !crate::main_thread::can_use_cocoa() {
        return None;
    }
    if reading.script.is_silent() {
        // 还是交给 Mac：SSML 读不读得懂要它说
        let mut heard = reading.heard();
        let marks = say.pieces.iter().filter(|p| p.kind == Kind::Bookmark);
        heard.records.extend(marks.map(|p| Record::Bookmark(0, p.text.clone())));
        heard.records.push_back(Record::End(true));
        heard.ended = true;
    }
    let hers = reading.clone();
    let started = crate::main_thread::on_main(move || {
        let (ssml, length) = (hers.script.ssml.as_ptr(), hers.script.ssml.len());
        let hear = Hear { to: Arc::into_raw(hers.clone()).cast(), sound, mark, gone };
        // 安全：在主线程上；ssml 在 hers 里；to 那一份由 gone 还
        let reader = unsafe { keainie_read(ssml, length, voice.as_ptr(), &hear) };
        if !reader.is_null() {
            *hers.reader.lock().unwrap_or_else(PoisonError::into_inner) = Some(Reader(reader));
        }
        !reader.is_null()
    });
    started.then_some(reading)
}

#[cfg(test)]
mod tests {
    use super::sentences;

    #[test]
    fn a_title_does_not_end_a_sentence() {
        let text = "Mr. Smith is 3.5 m tall. Really? 你好。再见。One\u{2029}two";
        let units: Vec<u16> = text.encode_utf16().collect();
        let found: Vec<String> =
            sentences(&units).iter().map(|(a, b)| String::from_utf16_lossy(&units[*a..*b]).trim().to_owned()).collect();
        assert_eq!(found, ["Mr. Smith is 3.5 m tall.", "Really?", "你好。", "再见。", "One", "two"]);
        assert!(sentences(&[]).is_empty());
    }
}
