// SPDX-License-Identifier: LGPL-2.1-or-later
//! 对象交给别的底座进程时怎么说：是哪一种、重新做出来要知道的几样（继承给子进程，[`crate::child`]；复制句柄，`crate::peer`）。
//! 带 fd 的（文件、共享内存），fd 另外交。

// arm64 上只有测试用
#![cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]

use crate::pipes::{Handed, Home};
use base_nt::console::End;
use base_nt::handles::HandleFlags;
use base_nt::info::Spent;
use base_nt::pipe::{Mode, Shape};
use base_nt::shared::Shared;
use base_nt::tuning::Look;

/// 对象到了别的进程怎么重新做出来
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum What {
    Event(Shared),
    Semaphore(Shared),
    Mutant(Shared),
    /// 要带一个 fd
    File(crate::files::Passed),
    /// 要带一个 fd；有名字的说是共用的表里哪一项
    Section(base_nt::section::Shape, Option<Shared>),
    /// Mac 的进程号；已经结束的带着最后的样子
    Process(u32, Option<Ended>),
    /// 还没结束的：Mac 的进程号、它自己说的。要带一个 fd，是已经连好、等着它结束的那条连接：
    /// 只交进程号的话，那边接的时候它可能已经没了（PL/inherit_ending、duplicate_ending）
    Watched(u32, About),
    /// 线程：它自己说的。没结束的要带一个 fd，是已经连好、等着它结束的那条连接
    Thread(base_nt::thread::About),
    /// 文档「DuplicateHandle」：普通本地键，用共享注册表里的完整路径和原来的视图、句柄记号。另带一条连接，见 dupkey.c。
    Key(Vec<u16>, u32, u32),
    /// 共用的显卡资源的 NT 句柄（[`base_nt::dxgk::Bundle`]）：表里哪一项，内存去问哪个 Mac 进程要（[`crate::surfaces`]）
    Dxgk(Shared, u32),
}

/// 还没结束的进程说自己：PEB 在哪、谁开的它、怎么跑、映像的路径
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About {
    pub peb: u64,
    pub parent: u32,
    pub look: Look,
    pub image: String,
}

/// 结束了的进程还答得出的：退出码、最后怎么跑、一共用过多少、映像的路径
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ended {
    pub exit: u32,
    pub look: Look,
    pub spent: Spent,
    pub image: String,
    /// 谁开的它
    pub parent: u32,
}

/// 交过去的对象，带着它的安全描述符（挨着放的样子，没有是空的）：那边多要权限也照它看（SM/child_section_2）。
/// 在共用的表里的（事件、信号量、互斥体，有名字的共享内存）描述符跟着那一项，这里是空的；没名字的共享内存抄一份，
/// 交过去以后再改的，那边不知道
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Carried {
    pub(crate) what: What,
    pub(crate) security: Vec<u8>,
}

impl Carried {
    /// 要不要带一个 fd
    pub(crate) fn has_fd(&self) -> bool {
        match &self.what {
            What::Thread(about) => about.over.is_none(),
            what => matches!(what, What::File(_) | What::Section(..) | What::Watched(..) | What::Key(..)),
        }
    }

    pub(crate) fn is_key(&self) -> bool {
        matches!(self.what, What::Key(..))
    }
}

/// 消息内容：一个个小端的数
#[derive(Default)]
pub(crate) struct Body(pub(crate) Vec<u8>);

impl Body {
    pub(crate) fn byte(mut self, value: u8) -> Body {
        self.0.push(value);
        self
    }
    pub(crate) fn number(mut self, value: u32) -> Body {
        self.0.extend_from_slice(&value.to_le_bytes());
        self
    }
    pub(crate) fn wide(mut self, value: u64) -> Body {
        self.0.extend_from_slice(&value.to_le_bytes());
        self
    }
    /// 一段：多长、内容
    pub(crate) fn piece(self, bytes: &[u8]) -> Body {
        let mut body = self.number(bytes.len() as u32);
        body.0.extend_from_slice(bytes);
        body
    }
    pub(crate) fn maybe(self, value: Option<u64>) -> Body {
        self.byte(value.is_some().into()).wide(value.unwrap_or(0))
    }
    pub(crate) fn flags(self, flags: HandleFlags) -> Body {
        self.byte(u8::from(flags.inherit) | u8::from(flags.protect) << 1)
    }
    pub(crate) fn carried(self, carried: &Carried) -> Body {
        let mut body = self.what(&carried.what).number(carried.security.len() as u32);
        body.0.extend_from_slice(&carried.security);
        body
    }
    /// 管道的样子
    pub(crate) fn shape(self, shape: &Shape) -> Body {
        self.number(shape.share)
            .number(shape.most)
            .byte(shape.message.into())
            .number(shape.inbound)
            .number(shape.outbound)
    }
    /// 管道的一端
    pub(crate) fn pipe_end(self, end: &Handed) -> Body {
        let body = self.byte(end.server.into()).shape(&end.shape).number(end.mode.pack()).number(end.other);
        let body =
            body.maybe(end.left.map(u64::from)).byte(end.cut.into()).text(&end.name).byte(end.home.is_some().into());
        end.home.iter().fold(body, |body, home| body.home(home))
    }
    /// 实例在哪
    pub(crate) fn home(self, home: &Home) -> Body {
        self.number(home.mac).wide(home.number).wide(home.turn)
    }
    /// 一串 UTF-16
    pub(crate) fn text(self, text: &[u16]) -> Body {
        let mut body = self.number(text.len() as u32);
        body.0.extend(text.iter().flat_map(|unit| unit.to_le_bytes()));
        body
    }
    fn what(self, what: &What) -> Body {
        match what {
            What::Event(s) => self.byte(1).number(s.index).wide(s.serial),
            What::Semaphore(s) => self.byte(2).number(s.index).wide(s.serial),
            What::Mutant(s) => self.byte(3).number(s.index).wide(s.serial),
            What::Dxgk(s, mac) => self.byte(11).number(s.index).wide(s.serial).number(*mac),
            What::File(crate::files::Passed {
                keeps_position,
                root,
                pipe,
                socket,
                guarded,
                hides_links,
                link,
                leaves,
                console,
                stream,
            }) => {
                let body = self.byte(4).byte((*keeps_position).into()).byte((*root).into());
                let body = body.byte((*guarded).into()).byte((*hides_links).into());
                // 经哪个名字开的：认得准的才有
                let body = match link {
                    None => body.byte(0),
                    Some(name) => {
                        let (second, nano) = name.added.unzip();
                        let body = body.byte(1).maybe(name.own);
                        body.maybe(second.map(|n| n as u64)).maybe(nano.map(|n| n as u64)).wide(name.place)
                    }
                };
                let body = match leaves {
                    None => body.byte(0),
                    Some((who, number)) => body.byte(1).wide(*who).wide(*number),
                };
                let (end, screen) = console.map_or((0, 0), |(end, id)| (1 + u8::from(end == End::Output), id));
                let body = body.byte(end).number(screen);
                let body = match stream {
                    None => body.byte(0),
                    Some(name) => body.byte(1).text(name),
                };
                let body = body.wide(socket.map_or(0, |socket| socket.pack())).byte(pipe.is_some().into());
                pipe.iter().fold(body, |body, pipe| body.pipe_end(pipe))
            }
            What::Section(shape, shared) => {
                let body = self.byte(5).maybe(shared.map(|s| s.serial)).number(shared.map_or(0, |s| s.index));
                body.number(shape.protect).number(shape.attributes).wide(shape.size)
            }
            What::Process(mac, None) => self.byte(6).number(*mac).byte(0),
            What::Process(mac, Some(ended)) => self.byte(6).number(*mac).byte(1).ended(ended),
            What::Watched(mac, about) => self.byte(7).number(*mac).about(about),
            What::Thread(about) => self.byte(8).thread(about),
            // wowmark.c 的 tags_*：旧的第 9 种只带视图，能照原样传的照旧。
            What::Key(path, view, tags) if *tags == view & base_nt::registry::view::KEY_WOW64_64KEY => {
                self.byte(9).text(path).number(*view)
            }
            What::Key(path, view, tags) => self.byte(10).text(path).number(*view).number(*tags),
        }
    }
    pub(crate) fn thread(self, about: &base_nt::thread::About) -> Body {
        let body = self.number(about.process).wide(about.id).wide(about.start).wide(about.teb).wide(about.created);
        body.maybe(about.over.map(u64::from))
    }
    pub(crate) fn look(self, look: Look) -> Body {
        let [first, second] = look.to_words();
        self.wide(first).wide(second)
    }
    pub(crate) fn spent(self, spent: Spent) -> Body {
        spent.to_words().into_iter().fold(self, Body::wide)
    }
    pub(crate) fn about(self, about: &About) -> Body {
        self.wide(about.peb).number(about.parent).look(about.look).piece(about.image.as_bytes())
    }
    /// 会变的（退出码、怎么跑、用过多少）在前头，[`crate::peer::report_exit`] 在信号处理里也照这个样子拼
    pub(crate) fn ended(self, ended: &Ended) -> Body {
        self.number(ended.exit).look(ended.look).spent(ended.spent).piece(ended.image.as_bytes()).number(ended.parent)
    }
}

pub(crate) struct Fields<'a>(pub(crate) &'a [u8]);

impl<'a> Fields<'a> {
    pub(crate) fn piece(&mut self) -> Option<&'a [u8]> {
        let length = self.number()? as usize;
        let (piece, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(piece)
    }
    pub(crate) fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }
    pub(crate) fn byte(&mut self) -> Option<u8> {
        self.bytes::<1>().map(|b| b[0])
    }
    pub(crate) fn number(&mut self) -> Option<u32> {
        self.bytes().map(u32::from_le_bytes)
    }
    pub(crate) fn wide(&mut self) -> Option<u64> {
        self.bytes().map(u64::from_le_bytes)
    }
    pub(crate) fn maybe(&mut self) -> Option<Option<u64>> {
        let (some, value) = (self.byte()? != 0, self.wide()?);
        Some(some.then_some(value))
    }
    pub(crate) fn flags(&mut self) -> Option<HandleFlags> {
        let bits = self.byte()?;
        Some(HandleFlags { inherit: bits & 1 != 0, protect: bits & 2 != 0 })
    }
    pub(crate) fn shared(&mut self) -> Option<Shared> {
        Some(Shared { index: self.number()?, serial: self.wide()? })
    }
    pub(crate) fn carried(&mut self) -> Option<Carried> {
        let what = self.what()?;
        let (security, rest) = self.number().and_then(|length| self.0.split_at_checked(length as usize))?;
        self.0 = rest;
        Some(Carried { what, security: security.to_vec() })
    }
    pub(crate) fn shape(&mut self) -> Option<Shape> {
        Some(Shape {
            share: self.number()?,
            most: self.number()?,
            message: self.byte()? != 0,
            inbound: self.number()?,
            outbound: self.number()?,
        })
    }
    pub(crate) fn pipe_end(&mut self) -> Option<Handed> {
        Some(Handed {
            server: self.byte()? != 0,
            shape: self.shape()?,
            mode: Mode::unpack(self.number()?),
            other: self.number()?,
            left: self.maybe()?.map(|left| left as u32),
            cut: self.byte()? != 0,
            name: self.text()?,
            home: if self.byte()? != 0 { Some(self.home()?) } else { None },
        })
    }
    pub(crate) fn home(&mut self) -> Option<Home> {
        Some(Home { mac: self.number()?, number: self.wide()?, turn: self.wide()? })
    }
    pub(crate) fn text(&mut self) -> Option<Vec<u16>> {
        let length = (self.number()? as usize).checked_mul(2)?;
        let (text, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(text.as_chunks::<2>().0.iter().map(|unit| u16::from_le_bytes(*unit)).collect())
    }
    fn what(&mut self) -> Option<What> {
        Some(match self.byte()? {
            1 => What::Event(self.shared()?),
            2 => What::Semaphore(self.shared()?),
            3 => What::Mutant(self.shared()?),
            11 => What::Dxgk(self.shared()?, self.number()?),
            4 => What::File(crate::files::Passed {
                keeps_position: self.byte()? != 0,
                root: self.byte()? != 0,
                guarded: self.byte()? != 0,
                hides_links: self.byte()? != 0,
                link: match self.byte()? {
                    0 => None,
                    _ => Some(crate::files::Handed {
                        own: self.maybe()?,
                        added: self.maybe()?.zip(self.maybe()?).map(|(second, nano)| (second as i64, nano as i64)),
                        place: self.wide()?,
                    }),
                },
                leaves: if self.byte()? != 0 { Some((self.wide()?, self.wide()?)) } else { None },
                console: match (self.byte()?, self.number()?) {
                    (0, _) => None,
                    (1, id) => Some((End::Input, id)),
                    (_, id) => Some((End::Output, id)),
                },
                stream: match self.byte()? {
                    0 => None,
                    _ => Some(self.text()?),
                },
                socket: crate::net::Carried::unpack(self.wide()?),
                pipe: if self.byte()? != 0 { Some(self.pipe_end()?) } else { None },
            }),
            5 => {
                let (serial, index) = (self.maybe()?, self.number()?);
                let (protect, attributes, size) = (self.number()?, self.number()?, self.wide()?);
                let shape = base_nt::section::Shape { protect, attributes, size };
                What::Section(shape, serial.map(|serial| Shared { index, serial }))
            }
            6 => What::Process(self.number()?, if self.byte()? == 0 { None } else { Some(self.ended()?) }),
            7 => What::Watched(self.number()?, self.about()?),
            8 => What::Thread(self.thread()?),
            // 文档「Accessing an Alternate Registry View」：视图和记号都不算进权限。
            code @ (9 | 10) => {
                use base_nt::registry::{view, KEY_WOW64_VIEWS};
                let path = self.text()?;
                let flags = self.number().filter(|v| v & !KEY_WOW64_VIEWS == 0)?;
                let tags = if code == 9 {
                    flags & view::KEY_WOW64_64KEY
                } else {
                    self.number().filter(|v| v & !view::HANDLE_TAGS == 0)?
                };
                What::Key(path, flags, tags)
            }
            _ => return None,
        })
    }
    pub(crate) fn thread(&mut self) -> Option<base_nt::thread::About> {
        Some(base_nt::thread::About {
            process: self.number()?,
            id: self.wide()?,
            start: self.wide()?,
            teb: self.wide()?,
            created: self.wide()?,
            over: self.maybe()?.map(|code| code as u32),
        })
    }
    pub(crate) fn look(&mut self) -> Option<Look> {
        Some(Look::from_words([self.wide()?, self.wide()?]))
    }
    pub(crate) fn spent(&mut self) -> Option<Spent> {
        let mut words = [0; 8];
        for word in &mut words {
            *word = self.wide()?;
        }
        Some(Spent::from_words(words))
    }
    pub(crate) fn about(&mut self) -> Option<About> {
        Some(About { peb: self.wide()?, parent: self.number()?, look: self.look()?, image: self.string()? })
    }
    pub(crate) fn ended(&mut self) -> Option<Ended> {
        let (exit, look, spent) = (self.number()?, self.look()?, self.spent()?);
        Some(Ended { exit, look, spent, image: self.string()?, parent: self.number()? })
    }
    pub(crate) fn string(&mut self) -> Option<String> {
        String::from_utf8(self.piece()?.to_vec()).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base_nt::registry::{view::KEY_WOW64_32KEY, view::KEY_WOW64_64KEY, KEY_READ, KEY_WOW64_VIEWS};

    /// wowmark.c 的 classes_*：共用键同名。视图两位原样来回，不把权限混进来。
    #[test]
    fn key_view_is_separate_from_access() {
        let path: Vec<_> = r"\REGISTRY\MACHINE\SOFTWARE\Classes".encode_utf16().collect();
        for (view, tags) in [
            (0, 0),
            (KEY_WOW64_32KEY, 0),
            (KEY_WOW64_64KEY, 0x100),
            (KEY_WOW64_VIEWS, 0x100),
            (0, 0xa00),
            (KEY_WOW64_32KEY, 0x201),
            (KEY_WOW64_64KEY, 0),
        ] {
            let key = Carried { what: What::Key(path.clone(), view, tags), security: Vec::new() };
            let bytes = Body::default().carried(&key).0;
            assert_eq!(Fields(&bytes).carried(), Some(key));
            for end in 0..bytes.len() {
                assert_eq!(Fields(&bytes[..end]).carried(), None);
            }
        }
        let invalid = Body::default().byte(9).text(&path).number(KEY_READ | KEY_WOW64_32KEY).number(0).0;
        assert_eq!(Fields(&invalid).carried(), None);
        let invalid = Body::default().byte(10).text(&path).number(0).number(KEY_READ).number(0).0;
        assert_eq!(Fields(&invalid).carried(), None);
    }

    #[test]
    fn everything_carried_reads_back_the_same() {
        let shared = Shared { index: 7, serial: 0x1_2345_6789 };
        let passed = |pipe| crate::files::Passed {
            keeps_position: true,
            root: false,
            pipe,
            socket: None,
            guarded: true,
            hides_links: false,
            link: None,
            leaves: None,
            console: None,
            stream: None,
        };
        let handed = |left: Option<u32>| Handed {
            server: left.is_some(),
            name: "管道\\A".encode_utf16().collect(),
            shape: Shape { share: 3, most: 255, message: true, inbound: 1, outbound: 2 },
            mode: Mode { message: true, no_wait: left.is_none() },
            left,
            cut: left.is_some(),
            other: 1234,
            home: left.map(|_| Home { mac: 77, number: 1 << 40, turn: 3 }),
        };
        let named = |own| Some(crate::files::Handed { own, added: own.map(|_| (-1, 999_999_999)), place: 7 });
        let socket = crate::net::Carried {
            create: base_nt::socket::Create { family: 23, kind: 1, protocol: 6 },
            listening: true,
            connected: false,
            bound: true,
            nonblocking: true,
        };
        let shape = base_nt::section::Shape { protect: 4, attributes: 0x400_0000, size: 1 << 33 };
        let thread = |over| base_nt::thread::About {
            process: 2004,
            id: 0x1_0104,
            start: 0x1_4000_1000,
            teb: 0x7FFD_1000,
            created: 1 << 60,
            over,
        };
        for what in [
            What::Key(r"\REGISTRY\USER\甲".encode_utf16().collect(), KEY_WOW64_64KEY, 0x100),
            What::Event(shared),
            What::Semaphore(shared),
            What::Mutant(shared),
            What::Dxgk(shared, 123),
            What::File(passed(None)),
            What::File(passed(Some(handed(None)))),
            What::File(passed(Some(handed(Some(9))))),
            What::File(crate::files::Passed { socket: Some(socket), ..passed(None) }),
            What::File(passed(Some(Handed { name: Vec::new(), ..handed(None) }))),
            What::File(crate::files::Passed {
                guarded: false,
                hides_links: true,
                link: named(Some(7)),
                ..passed(None)
            }),
            What::File(crate::files::Passed { link: named(None), ..passed(None) }),
            What::File(crate::files::Passed { console: Some((End::Input, 0)), ..passed(None) }),
            What::File(crate::files::Passed { console: Some((End::Output, 7)), ..passed(None) }),
            What::File(crate::files::Passed { stream: Some(vec![0x6E, 0x4E2D]), ..passed(None) }),
            What::File(crate::files::Passed { guarded: false, leaves: Some((1 << 40 | 3, 9)), ..passed(None) }),
            What::Section(shape.clone(), Some(shared)),
            What::Section(shape, None),
            What::Process(123, None),
            What::Thread(thread(None)),
            What::Thread(thread(Some(0xC000_013A))),
            What::Process(
                123,
                Some(Ended {
                    exit: 0xC000_0005,
                    look: Look::NEW.with_class(3).unwrap(),
                    spent: Spent { resident_peak: 1 << 40, faults: 2, traffic: [3, 4, 5, 6, 7, 8] },
                    image: "Z:\\雪.exe".into(),
                    parent: 2004,
                }),
            ),
            What::Watched(
                123,
                About {
                    peb: 0x7FFF_1234_5000,
                    parent: 2004,
                    look: Look::NEW.with_class(3).unwrap(),
                    image: "Z:\\雪.exe".into(),
                },
            ),
        ] {
            let what = Carried { security: if what == What::Event(shared) { vec![] } else { vec![1, 2, 3] }, what };
            let body = Body::default().carried(&what).byte(9).0;
            let mut fields = Fields(&body);
            assert_eq!(fields.carried().as_ref(), Some(&what));
            assert_eq!((fields.byte(), fields.byte()), (Some(9), None));
            // 少一个字节的读不出来，不乱读
            let short = Body::default().carried(&what).0;
            assert_eq!(Fields(&short[..short.len() - 1]).carried(), None);
        }
        assert_eq!(Fields(&[99]).carried(), None);
        // 说有四十亿段、后面却没有的：读不出来，也不先要那么多内存
        let lie = Body::default().byte(5).maybe(None).number(0).number(4).number(0).wide(0).number(u32::MAX).0;
        assert_eq!(Fields(&lie).carried(), None);
    }
}
