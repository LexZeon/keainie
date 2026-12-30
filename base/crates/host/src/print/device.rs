// SPDX-License-Identifier: LGPL-2.1-or-later
//! 微软 DEVMODEW、DeviceCapabilities、GetDeviceCaps。和 IPP 的换算只做一次，DC 和 PDF 用同一份纸。
use std::ffi::{c_char, CStr, CString};
use std::sync::OnceLock;

#[derive(Clone, Debug)]
pub(super) struct Paper {
    pub id: u16,
    pub label: String,
    pub media: String,
    // CUPS cups_size_t，宽、高、左、上、右、下，百分之一毫米
    pub size: [i32; 6],
}

// 微软 DEVMODE 的 DMPAPER_*、PWG 5101.1。自定义纸从 DMPAPER_USER 开始。
const PAPERS: &[(u16, &str, &str, i32, i32)] = &[
    (9, "A4", "iso_a4_210x297mm", 21000, 29700),
    (1, "Letter", "na_letter_8.5x11in", 21590, 27940),
    (8, "A3", "iso_a3_297x420mm", 29700, 42000),
    (11, "A5", "iso_a5_148x210mm", 14800, 21000),
    (70, "A6", "iso_a6_105x148mm", 10500, 14800),
    (5, "Legal", "na_legal_8.5x14in", 21590, 35560),
    (3, "Tabloid", "na_ledger_11x17in", 27940, 43180),
    (13, "B5 (JIS)", "jis_b5_182x257mm", 18200, 25700),
];
// 真 Windows print.c 的 --reuse 和 --fresh：EnumFormsW 先列系统表单（千分之一毫米），
// 再列驱动扩展纸。DeviceCapabilities 只列设备支持的子集，且尺寸已经截到十分之一毫米。
const BUILTIN_FORMS: &[(i32, i32)] = &[
    (215900, 279400),
    (215900, 279400),
    (279400, 431800),
    (431800, 279400),
    (215900, 355600),
    (139700, 215900),
    (184150, 266700),
    (297000, 420000),
    (210000, 297000),
    (210000, 297000),
    (148000, 210000),
    (257000, 364000),
    (182000, 257000),
    (215900, 330200),
    (215000, 275000),
    (254000, 355600),
    (279400, 431800),
    (215900, 279400),
    (98425, 225425),
    (104775, 241300),
    (114300, 263525),
    (120650, 279400),
    (127000, 292100),
    (431800, 558800),
    (558800, 863600),
    (863600, 1117600),
    (110000, 220000),
    (162000, 229000),
    (324000, 458000),
    (229000, 324000),
    (114000, 162000),
    (114000, 229000),
    (250000, 353000),
    (176000, 250000),
    (176000, 125000),
    (110000, 230000),
    (98425, 190500),
    (92075, 165100),
    (377825, 279400),
    (215900, 304800),
    (215900, 330200),
    (250000, 353000),
    (100000, 148000),
    (228600, 279400),
    (254000, 279400),
    (381000, 279400),
    (220000, 220000),
    (1, 1),
    (1, 1),
    (241300, 304800),
    (241300, 381000),
    (304800, 457200),
    (235458, 322326),
    (215900, 279400),
    (210000, 297000),
    (241300, 304800),
    (227000, 356000),
    (305000, 487000),
    (215900, 322326),
    (210000, 330000),
    (148000, 210000),
    (182000, 257000),
    (322000, 445000),
    (174000, 235000),
    (201000, 276000),
    (420000, 594000),
    (297000, 420000),
    (322000, 445000),
    (200000, 148000),
    (105000, 148000),
    (240000, 332000),
    (216000, 277000),
    (120000, 235000),
    (90000, 205000),
    (279400, 215900),
    (420000, 297000),
    (297000, 210000),
    (210000, 148000),
    (364000, 257000),
    (257000, 182000),
    (148000, 100000),
    (148000, 200000),
    (148000, 105000),
    (332000, 240000),
    (277000, 216000),
    (235000, 120000),
    (205000, 90000),
    (128000, 182000),
    (182000, 128000),
    (304932, 279521),
    (105000, 235000),
    (235000, 105000),
    (188000, 260000),
    (130000, 184000),
    (140000, 203000),
    (102000, 165000),
    (102000, 176000),
    (125000, 176000),
    (110000, 208000),
    (110000, 220000),
    (120000, 230000),
    (160000, 230000),
    (120000, 309000),
    (229000, 324000),
    (324000, 458000),
    (260000, 188000),
    (184000, 130000),
    (203000, 140000),
    (165000, 102000),
    (176000, 102000),
    (176000, 125000),
    (208000, 110000),
    (220000, 110000),
    (230000, 120000),
    (230000, 160000),
    (309000, 120000),
    (324000, 229000),
    (458000, 324000),
];

pub(super) struct Form {
    pub label: String,
    pub size: [i32; 2],
    pub flags: u32,
}

pub(super) fn pdf_forms() -> &'static [Form] {
    static FORMS: OnceLock<Vec<Form>> = OnceLock::new();
    FORMS.get_or_init(|| {
        let mut forms: Vec<_> = BUILTIN_FORMS
            .iter()
            .enumerate()
            .map(|(i, &(w, h))| {
                // 真机没有收名字。能用设备的纸名就沿用，其余用尺寸和编号区分同样大小的表单。
                let label = PDF_PAPERS.iter().find(|p| usize::from(p.0) == i + 1).map_or_else(
                    || format!("{} × {} mm ({})", f64::from(w) / 1000., f64::from(h) / 1000., i + 1),
                    |p| p.1.to_string(),
                );
                Form { label, size: [w, h], flags: 1 }
            })
            .collect();
        for &(id, label, w, h) in PDF_PAPERS {
            if usize::from(id) > BUILTIN_FORMS.len() {
                forms.push(Form { label: label.into(), size: [w * 100, h * 100], flags: 2 });
            }
        }
        forms
    })
}

// 真 Windows 2025 print.c 的 paper_00～83，按 DC_PAPERS 和 DC_PAPERSIZE 同序。
// 驱动扩展纸没有问到名字，用实际尺寸作标签。只供虚拟设备，单位为十分之一毫米。
const PDF_PAPERS: &[(u16, &str, i32, i32)] = &[
    (1, "Letter", 2159, 2794),
    (3, "Tabloid", 2794, 4318),
    (5, "Legal", 2159, 3556),
    (6, "Statement", 1397, 2159),
    (7, "Executive", 1841, 2667),
    (8, "A3", 2970, 4200),
    (9, "A4", 2100, 2970),
    (11, "A5", 1480, 2100),
    (12, "B4 JIS", 2570, 3640),
    (13, "B5 (JIS)", 1820, 2570),
    (19, "Envelope 9", 984, 2254),
    (20, "Envelope 10", 1047, 2413),
    (24, "ANSI C", 4318, 5588),
    (25, "ANSI D", 5588, 8636),
    (26, "ANSI E", 8636, 11176),
    (27, "Envelope DL", 1100, 2200),
    (28, "Envelope C5", 1620, 2290),
    (30, "Envelope C4", 2290, 3240),
    (34, "Envelope B5", 1760, 2500),
    (37, "Monarch", 984, 1905),
    (43, "Postcard", 1000, 1480),
    (66, "A2", 4200, 5940),
    (70, "A6", 1050, 1480),
    (71, "Kaku 2", 2400, 3320),
    (72, "Kaku 3", 2160, 2770),
    (73, "Chou 3", 1200, 2350),
    (74, "Chou 4", 900, 2050),
    (91, "You 4", 1050, 2350),
    (119, "711.2 × 1016 mm", 7112, 10160),
    (120, "228.6 × 304.8 mm", 2286, 3048),
    (121, "304.8 × 457.2 mm", 3048, 4572),
    (122, "457.2 × 609.6 mm", 4572, 6096),
    (123, "609.6 × 914.4 mm", 6096, 9144),
    (124, "762 × 1066.8 mm", 7620, 10668),
    (125, "914.4 × 1219.2 mm", 9144, 12192),
    (126, "50.8 × 88.9 mm", 508, 889),
    (127, "55 × 85 mm", 550, 850),
    (128, "55 × 91 mm", 550, 910),
    (129, "355.6 × 431.8 mm", 3556, 4318),
    (130, "88.9 × 127 mm", 889, 1270),
    (131, "90 × 225 mm", 900, 2250),
    (132, "197 × 267 mm", 1970, 2670),
    (133, "190 × 240 mm", 1900, 2400),
    (134, "119 × 197 mm", 1190, 1970),
    (135, "89 × 119 mm", 890, 1190),
    (136, "76.2 × 127 mm", 762, 1270),
    (137, "127 × 203.2 mm", 1270, 2032),
    (138, "330.2 × 482.6 mm", 3302, 4826),
    (139, "254 × 304.8 mm", 2540, 3048),
    (140, "101.6 × 101.6 mm", 1016, 1016),
    (141, "127 × 127 mm", 1270, 1270),
    (142, "89 × 89 mm", 890, 890),
    (143, "254 × 381 mm", 2540, 3810),
    (144, "114 × 162 mm", 1140, 1620),
    (145, "120 × 176 mm", 1200, 1760),
    (146, "304.8 × 406.4 mm", 3048, 4064),
    (147, "330.2 × 558.8 mm", 3302, 5588),
    (148, "142 × 205 mm", 1420, 2050),
    (149, "406.4 × 508 mm", 4064, 5080),
    (150, "431.8 × 609.6 mm", 4318, 6096),
    (151, "457.2 × 558.8 mm", 4572, 5588),
    (152, "508 × 762 mm", 5080, 7620),
    (153, "215 × 345 mm", 2150, 3450),
    (154, "250 × 353 mm", 2500, 3530),
    (155, "257 × 364 mm", 2570, 3640),
    (156, "300 × 900 mm", 3000, 9000),
    (157, "762 × 1016 mm", 7620, 10160),
    (158, "324 × 458 mm", 3240, 4580),
    (159, "353 × 500 mm", 3530, 5000),
    (160, "364 × 515 mm", 3640, 5150),
    (161, "458 × 648 mm", 4580, 6480),
    (162, "500 × 707 mm", 5000, 7070),
    (163, "515 × 728 mm", 5150, 7280),
    (164, "648 × 917 mm", 6480, 9170),
    (165, "707 × 1000 mm", 7070, 10000),
    (166, "917 × 1297 mm", 9170, 12970),
    (167, "98 × 148 mm", 980, 1480),
    (168, "54 × 86 mm", 540, 860),
    (169, "841 × 1189 mm", 8410, 11890),
    (170, "594 × 841 mm", 5940, 8410),
    (171, "98 × 190 mm", 980, 1900),
    (172, "101.6 × 152.4 mm", 1016, 1524),
    (173, "127 × 177.8 mm", 1270, 1778),
    (174, "203.2 × 254 mm", 2032, 2540),
];

pub(super) struct Device {
    pub name: String,
    pub queue: Option<CString>,
    pub preferred: bool,
    caps: OnceLock<Caps>,
}

#[derive(Clone)]
pub(super) struct Caps {
    pdf: bool,
    pub papers: Vec<Paper>,
    pub duplex: bool,
    pub color: bool,
    pub default: Mode,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Mode {
    pub paper: u16,
    pub orientation: u16,
    pub copies: u16,
    pub sides: u16,
    pub color: u16,
    pub dpi: u16,
    pub sheet: Option<[i32; 2]>,
}

#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub(crate) struct Page {
    pub size: [i32; 6],
    pub dpi: i32,
    pub color: bool,
    pdf: bool,
}

fn standard(letter: bool) -> Caps {
    let papers = PAPERS
        .iter()
        .map(|&(id, label, media, w, h)| Paper {
            id,
            label: label.into(),
            media: media.into(),
            size: [w, h, 0, 0, 0, 0],
        })
        .collect();
    Caps {
        pdf: false,
        papers,
        duplex: true,
        color: true,
        default: Mode {
            paper: if letter { 1 } else { 9 },
            orientation: 1,
            copies: 1,
            sides: 1,
            color: 2,
            dpi: 300,
            sheet: None,
        },
    }
}

// 真 Windows print/windows-2025.tsv 的 enum_mode、merged、papers。默认纸仍取当地常用纸。
fn virtual_pdf(letter: bool) -> Caps {
    let mut caps = standard(letter);
    caps.pdf = true;
    caps.duplex = false;
    caps.default.dpi = 600;
    caps.papers = PDF_PAPERS
        .iter()
        .map(|&(id, label, w, h)| Paper {
            id,
            label: label.into(),
            media: String::new(),
            size: [w * 10, h * 10, 0, 0, 0, 0],
        })
        .collect();
    caps
}

#[cfg(test)]
pub(super) fn fake_queue() -> Device {
    Device {
        name: "test".into(),
        queue: Some(c"test".to_owned()),
        preferred: false,
        caps: OnceLock::from(standard(false)),
    }
}

// 微软 DEVMODEW.dmDeviceName 是 32 个 WCHAR（含结尾的 0）。放不下用短名，不能截断代理对。
fn pdf_name(name: String) -> String {
    if name.encode_utf16().count() < 32 && !name.contains(char::is_control) {
        name
    } else {
        "PDF".into()
    }
}

type Add = extern "C" fn(&mut Vec<Device>, *const c_char, bool);
type AddPaper = extern "C" fn(&mut Caps, *const c_char, &[i32; 6], bool);
unsafe extern "C" {
    fn keainie_destinations(data: *mut std::ffi::c_void, add: Add) -> bool;
    fn keainie_media_info(
        name: *const c_char,
        data: *mut std::ffi::c_void,
        add: AddPaper,
        settings: &mut [i32; 7],
    ) -> bool;
    fn keainie_letter() -> bool;
}

// CUPS 回调同步完成，字符串只在回调里借，复制队列名以免以后顺序变了印到另一台。
extern "C" fn add(devices: &mut Vec<Device>, name: *const c_char, preferred: bool) {
    if name.is_null() {
        return;
    }
    let queue = unsafe { CStr::from_ptr(name) }.to_owned();
    let mut name = queue.to_string_lossy().into_owned();
    if devices.iter().any(|d| d.name.eq_ignore_ascii_case(&name)) {
        name.push_str(" (CUPS)")
    }
    devices.push(Device { name, queue: Some(queue), preferred, caps: OnceLock::new() });
}

pub(super) fn catalog(letter: bool, enumerate: impl FnOnce(&mut Vec<Device>, Add)) -> Vec<Device> {
    let mut list = vec![Device {
        name: pdf_name(crate::texts::say!("printer.pdf")),
        queue: None,
        preferred: false,
        caps: OnceLock::from(virtual_pdf(letter)),
    }];
    enumerate(&mut list, add);
    if !list.iter().any(|d| d.preferred) {
        list[0].preferred = true
    }
    list
}

pub(super) fn devices() -> &'static [Device] {
    static ALL: OnceLock<Vec<Device>> = OnceLock::new();
    // 查系统、接回调的时候不占初始化锁。两个线程一起问，先放进去的那份作准。
    if let Some(list) = ALL.get() {
        return list;
    }
    let list = {
        let test = cfg!(test) || std::env::var_os("KEAINIE_BASE_PRINT_TEST").is_some();
        // small.sh 指定 en-US，照 CLDR 的美国纸张用 Letter，不受跑题的 Mac 地区影响。
        let letter =
            (test && std::env::var("KEAINIE_BASE_LANG").as_deref() == Ok("en-US")) || unsafe { keainie_letter() };
        catalog(letter, |list, cb| {
            if !test {
                unsafe {
                    keainie_destinations(std::ptr::from_mut(list).cast(), cb);
                }
            }
        })
    };
    ALL.get_or_init(|| list)
}

extern "C" fn add_paper(caps: &mut Caps, name: *const c_char, size: &[i32; 6], preferred: bool) {
    let [w, h, l, t, r, b] = *size;
    if name.is_null()
        || caps.papers.len() >= 32000
        || size.iter().any(|&n| !(0..=327670).contains(&n))
        || l + r >= w
        || t + b >= h
    {
        return;
    }
    let media = unsafe { CStr::from_ptr(name) }.to_string_lossy().into_owned();
    let (id, label) = PAPERS
        .iter()
        .find(|p| p.3 == w && p.4 == h)
        .map_or((256 + caps.papers.len() as u16, media.as_str()), |p| (p.0, p.1));
    let p = Paper { id, label: label.into(), media, size: *size };
    if let Some(old) = caps.papers.iter_mut().find(|old| old.id == id) {
        if preferred {
            *old = p
        }
    } else {
        caps.papers.push(p)
    }
    if preferred || caps.papers.len() == 1 {
        caps.default.paper = id
    }
}

impl Device {
    pub fn caps(&self) -> &Caps {
        if let Some(caps) = self.caps.get() {
            return caps;
        }
        let caps = self.query();
        self.caps.get_or_init(|| caps)
    }
    fn query(&self) -> Caps {
        let mut caps = standard(unsafe { keainie_letter() });
        let Some(queue) = &self.queue else { return caps };
        let mut details = Caps { papers: vec![], ..caps.clone() };
        let mut s = [0; 7];
        // 公开 IPP 能力拿不到时仍允许程序排版。没有报告的双面和彩色能力不能承诺给程序。
        unsafe {
            keainie_media_info(queue.as_ptr(), std::ptr::from_mut(&mut details).cast(), add_paper, &mut s);
        }
        if !details.papers.is_empty() {
            caps = details
        }
        caps.duplex = s[0] != 0;
        caps.color = s[1] != 0;
        let m = &mut caps.default;
        m.sides = if caps.duplex { s[2].clamp(1, 3) as u16 } else { 1 };
        m.color = s[3].clamp(1, 2) as u16;
        if (72..=9600).contains(&s[4]) {
            m.dpi = s[4] as u16
        }
        m.copies = s[5].clamp(1, 32767) as u16;
        m.orientation = s[6].clamp(1, 2) as u16;
        caps
    }
}

pub(super) fn wide(s: &str, buf: &mut [u8]) {
    for (u, b) in s.encode_utf16().take((buf.len() / 2).saturating_sub(1)).zip(buf.as_chunks_mut::<2>().0.iter_mut()) {
        b.copy_from_slice(&u.to_le_bytes());
    }
}

impl Caps {
    pub fn paper(&self, m: Mode) -> Option<&Paper> {
        self.papers.iter().find(|p| p.id == m.paper)
    }
    pub fn page(&self, m: Mode) -> Option<Page> {
        let size = self.paper(m)?.size;
        let [w, h, l, t, r, b] = size;
        let mut size = if m.orientation == 2 { [h, w, b, l, t, r] } else { size };
        // ID2D1PrintControl::AddPage 给的是已排好方向的整页大小，单位换成百分之一毫米。
        if let Some([width, height]) = m.sheet {
            if width <= l + r || height <= t + b {
                return None;
            }
            size[..2].copy_from_slice(&[width, height]);
        }
        Some(Page { size, dpi: m.dpi.into(), color: m.color == 2, pdf: self.pdf })
    }
    // 文档「DocumentProperties」「DEVMODEW」：只合并 dmFields 点到且 dmSize 覆盖的字段。
    pub fn merge(&self, bytes: &[u8]) -> Option<Mode> {
        let word = |i: usize| bytes.get(i..i + 2).and_then(|b| b.try_into().ok()).map(u16::from_le_bytes);
        let size = usize::from(word(68)?);
        if size < 76 {
            return None;
        }
        let fields = word(72)?;
        let value = |bit: u16, at: usize| (fields & bit != 0 && size >= at + 2).then(|| word(at)).flatten();
        let mut m = self.default;
        if let Some(paper) = value(2, 78).filter(|id| self.papers.iter().any(|p| p.id == *id)) {
            m.paper = paper
        }
        if let Some(o @ 1..=2) = value(1, 76) {
            m.orientation = o
        }
        if let Some(n @ 1..=32767) = value(0x100, 86) {
            m.copies = n
        }
        if let Some(s @ 1..=3) = value(0x1000, 94).filter(|_| self.duplex) {
            m.sides = s
        }
        if let Some(c @ 1..=2) = value(0x800, 92).filter(|_| self.color && !self.pdf) {
            m.color = c
        }
        Some(m)
    }
    pub fn encode(&self, name: &str, m: Mode) -> Option<[u8; 220]> {
        let mut out = [0u8; 220];
        let p = self.paper(m)?;
        wide(name, &mut out[..64]);
        wide(&p.label, &mut out[102..166]);
        // DM_ORIENTATION、PAPERSIZE、COPIES、PRINTQUALITY、COLOR、DUPLEX、YRESOLUTION、FORMNAME。
        let fields = 0x2503 | if self.color { 0x800 } else { 0 } | if self.duplex { 0x1000 } else { 0 };
        for (offset, value) in [
            (64, 0x401),
            (66, 1),
            (68, 220),
            (72, fields),
            (74, 1),
            (76, m.orientation),
            (78, m.paper),
            (80, ((p.size[1] + 5) / 10) as u16),
            (82, ((p.size[0] + 5) / 10) as u16),
            (84, if self.pdf { 100 } else { 0 }),
            (86, m.copies),
            (88, if self.pdf { 15 } else { 7 }),
            (90, m.dpi),
            (92, m.color),
            (94, m.sides),
            (96, m.dpi),
            (98, if self.pdf { 3 } else { 0 }),
            (100, u16::from(self.pdf)),
        ] {
            out[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
        }
        Some(out)
    }
}

impl Page {
    fn px(self, n: i32) -> i32 {
        ((i64::from(n) * i64::from(self.dpi) + 1270) / 2540) as i32
    }
    pub fn cap(self, key: u32) -> i32 {
        let [w, h, l, t, r, b] = self.size;
        // 真 Windows print/windows-2025.tsv。只在虚拟设备上答这一组，驱动版本仍是自己的。
        if self.pdf {
            match key {
                12 => return 32,
                18 => return 40,
                24 => return 8,
                28 => return 511,
                30 => return 254,
                32 => return 255,
                34 => return 23863,
                38 => return 28313,
                44 => return 848,
                106 => return 20,
                108 | 120 => return 0,
                117 => return self.px(h),
                118 => return self.px(w),
                _ => {}
            }
        }
        let bits = if self.color { 24 } else { 1 };
        // GetDeviceCaps：可打印区用毫米和设备像素各答一次。PHYSICAL* 按整张纸和左上角留白答。
        match key {
            0 => 1,
            2 => 2,
            4 => (w - l - r + 50) / 100,
            6 => (h - t - b + 50) / 100,
            8 => self.px(w - r) - self.px(l),
            10 => self.px(h - b) - self.px(t),
            12 | 108 => bits,
            14 | 36 => 1,
            16 | 18 => -1,
            24 => {
                if self.color {
                    -1
                } else {
                    2
                }
            }
            28 => 1 | 2 | 8,
            30 => 2 | 4,
            32 => 1 | 2 | 8,
            34 => 1,
            38 => 1 | 0x80 | 0x200 | 0x800 | 0x2000,
            40 | 42 | 88 | 90 => self.dpi,
            44 => (f64::from(self.dpi) * std::f64::consts::SQRT_2).round() as i32,
            110 => self.px(w),
            111 => self.px(h),
            112 => self.px(l),
            113 => self.px(t),
            120 => 1 | 2 | 0x10,
            _ => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pdf_forms_are_not_the_supported_papers() {
        let forms = pdf_forms();
        assert_eq!(forms.len(), 174);
        assert_eq!(forms[18].size, [98425, 225425]);
        assert_eq!(forms[117].flags, 1);
        assert_eq!(forms[118].flags, 2);
        for &(id, label, w, h) in PDF_PAPERS {
            let form = &forms[usize::from(id) - 1];
            assert_eq!(form.label, label);
            assert_eq!(form.size.map(|v| v / 100), [w, h]);
        }
    }

    #[test]
    fn ipp_papers_and_margins() {
        let mut caps = Caps { papers: vec![], ..standard(false) };
        add_paper(&mut caps, c"custom".as_ptr(), &[10000, 15000, 100, 200, 300, 400], false);
        add_paper(&mut caps, c"bad".as_ptr(), &[1, 2, 1, 2, 3, 4], true);
        add_paper(&mut caps, c"iso_a4_210x297mm".as_ptr(), &[21000, 29700, 200, 300, 400, 500], true);
        assert_eq!(caps.papers.len(), 2);
        assert_eq!(caps.default.paper, 9);
        let mode = Mode { orientation: 2, paper: 256, ..caps.default };
        let page = caps.page(mode).unwrap();
        assert_eq!(page.size, [15000, 10000, 400, 100, 200, 300]);
        assert_eq!([4, 6, 112, 113].map(|k| page.cap(k)), [144, 96, 47, 12]);
        assert_eq!(caps.merge(&caps.encode("PDF", mode).unwrap()), Some(mode));
    }
    #[test]
    fn default_and_modes() {
        assert_eq!(pdf_name("😀".repeat(16)), "PDF");
        let only = catalog(false, |_, _| {});
        assert_eq!(only[0].name, "存成 PDF");
        assert!(only[0].preferred);
        let all = catalog(true, |list, f| {
            f(list, c"one".as_ptr(), false);
            f(list, c"two".as_ptr(), true)
        });
        assert_eq!(all.iter().position(|d| d.preferred), Some(2));
        let caps = all[0].caps();
        assert_eq!(caps.default.paper, 1);
        assert_eq!(caps.papers.len(), 84);
        let ids: std::collections::BTreeSet<_> = caps.papers.iter().map(|p| p.id).collect();
        assert_eq!(ids.len(), 84);
        let encoded = caps.encode("PDF", caps.default).unwrap();
        assert_eq!(&encoded[68..76], &[220, 0, 0, 0, 3, 45, 1, 0]);
        let ipp = standard(true);
        let single = Mode { color: 1, sides: 3, ..ipp.default };
        assert_eq!(ipp.merge(&ipp.encode("queue", single).unwrap()), Some(single));
        assert_eq!(ipp.page(single).unwrap().cap(12), 1);
        let m = Mode { paper: 9, copies: 5, orientation: 2, ..caps.default };
        let input = Mode { sides: 3, color: 1, ..m };
        let mut bytes = caps.encode("PDF", input).unwrap();
        bytes[73] |= 0x10;
        assert_eq!(caps.merge(&bytes), Some(m));
        bytes[72] = 0;
        assert_eq!(caps.merge(&bytes).unwrap().paper, 1);
        let page = caps.page(m).unwrap();
        assert_eq!([page.cap(110), page.cap(111), page.cap(12)], [7016, 4961, 32]);
        let p = Page { size: [21590, 27940, 254, 508, 254, 508], dpi: 300, color: true, pdf: false };
        assert_eq!([8, 10, 112, 113].map(|k| p.cap(k)), [2490, 3180, 30, 60]);
    }
}
