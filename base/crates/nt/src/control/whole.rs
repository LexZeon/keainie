// SPDX-License-Identifier: LGPL-2.1-or-later
//! 把盘当设备打开（`\\.\C:`、`\\.\PhysicalDrive0`）以后能问什么，和挂载点那个设备（`\\.\MountPointManager`）。
//!
//! 依据：文档「Disk Management Control Codes」「Volume Management Control Codes」「STORAGE_PROPERTY_QUERY」
//! 「IOCTL_MOUNTMGR_QUERY_POINTS」，和真答案（`tools/nt-answers/twenty/diskdev.c`）。
//!
//! Mac 的一块盘对外是 0 号盘，每个盘符是它的一个分区，分区的号和 `\Device\HarddiskVolume<几>` 的号一样。
//! **只答大小、样子和读写了多少：盘上的原始内容不给读，也不给写。**

use crate::file::{FILE_APPEND_DATA, FILE_READ_DATA, FILE_WRITE_DATA};
use crate::Status;

/// 打开的是哪个
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    /// 大写的盘符
    Volume(u8),
    /// 0 号盘
    Disk,
}

/// 从开机起读写了多少（文档「DISK_PERFORMANCE」），时间的单位是 100 纳秒
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub read: u64,
    pub written: u64,
    pub reading: u64,
    pub writing: u64,
    pub idle: u64,
    pub reads: u32,
    pub writes: u32,
    /// 现在几点（FILETIME）
    pub now: u64,
}

/// 打开的盘或者卷
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Whole {
    pub which: Which,
    /// 有哪些盘符，各多大
    pub parts: Vec<(u8, u64)>,
}

const SECTOR: u64 = 512;
/// 一个柱面：255 个磁头、63 个扇区
const CYLINDER: u64 = 255 * 63 * SECTOR;
/// 头一个分区以前留给系统的，和真答案一样大
const START: u64 = 0x740_0000;
/// 分区表在盘尾还有一份
const END: u64 = 0x10_0000;
/// 这块盘、各个卷的号：自己定的，不从 Mac 的盘上取
const DISK_ID: [u8; 16] = *b"Keainie\x40\x80\0disk\0\0";

const fn code(device: u32, function: u32, access: u32) -> u32 {
    device << 16 | access << 14 | function << 2
}
const DISK: u32 = 7;
const STORAGE: u32 = 0x2d;
const VOLUME: u32 = 0x56;
const GET_DRIVE_GEOMETRY: u32 = code(DISK, 0, 0);
const IS_WRITABLE: u32 = code(DISK, 9, 0);
const PERFORMANCE: u32 = code(DISK, 8, 0);
const VERIFY: u32 = code(DISK, 5, 0);
const GET_PARTITION_INFO: u32 = code(DISK, 1, 1);
const GET_PARTITION_INFO_EX: u32 = code(DISK, 0x12, 0);
const GET_DRIVE_LAYOUT_EX: u32 = code(DISK, 0x14, 0);
const GET_LENGTH_INFO: u32 = code(DISK, 0x17, 1);
const GET_DRIVE_GEOMETRY_EX: u32 = code(DISK, 0x28, 0);
const GET_CACHE_INFORMATION: u32 = code(DISK, 0x35, 1);
const GET_DISK_ATTRIBUTES: u32 = code(DISK, 0x3c, 0);
const DISK_CHECK_VERIFY: u32 = code(DISK, 0x200, 1);
const SMART_GET_VERSION: u32 = code(DISK, 0x20, 1);
const STORAGE_CHECK_VERIFY: u32 = code(STORAGE, 0x200, 1);
const STORAGE_CHECK_VERIFY2: u32 = code(STORAGE, 0x200, 0);
const GET_MEDIA_TYPES_EX: u32 = code(STORAGE, 0x301, 0);
const GET_HOTPLUG_INFO: u32 = code(STORAGE, 0x305, 0);
const GET_DEVICE_NUMBER: u32 = code(STORAGE, 0x420, 0);
const READ_CAPACITY: u32 = code(STORAGE, 0x450, 1);
const QUERY_PROPERTY: u32 = code(STORAGE, 0x500, 0);
const GET_VOLUME_DISK_EXTENTS: u32 = code(VOLUME, 0, 0);
const IS_CLUSTERED: u32 = code(VOLUME, 12, 0);
const GET_GPT_ATTRIBUTES: u32 = code(VOLUME, 14, 0);
const QUERY_UNIQUE_ID: u32 = code(0x4d, 0, 0);
const QUERY_DEVICE_NAME: u32 = code(0x4d, 2, 0);
const SCSI_GET_ADDRESS: u32 = code(4, 0x406, 0);

/// 控制码里写的权限（文档「Defining I/O Control Codes」的 RequiredAccess）：1 要能读，2 要能写
fn allowed(code: u32, access: u32) -> bool {
    (code >> 14 & 1 == 0 || access & FILE_READ_DATA != 0) && (code >> 14 & 2 == 0 || access & FILE_WRITE_DATA != 0)
}

/// 盘上的文件、文件夹收到设备的控制码：先看权限，再答写法不对（diskdev.c 的 folder）
pub fn on_a_file(code: u32, access: u32) -> Status {
    if allowed(code, access) {
        Status::INVALID_PARAMETER
    } else {
        Status::ACCESS_DENIED
    }
}

/// 卷的名字里那个号
pub fn volume_id(letter: u8) -> [u8; 16] {
    let mut id = *b"Keainie\x40\x80\0volume";
    id[9] = letter;
    id
}

pub fn volume_name(letter: u8) -> String {
    let id = volume_id(letter);
    let word = |at: usize| u16::from_le_bytes([id[at], id[at + 1]]);
    let first = u32::from_le_bytes([id[0], id[1], id[2], id[3]]);
    let tail: String = id[10..].iter().map(|byte| format!("{byte:02x}")).collect();
    format!("Volume{{{first:08x}-{:04x}-{:04x}-{:02x}{:02x}-{tail}}}", word(4), word(6), id[8], id[9])
}

/// `Volume{…}` 是哪个盘符，大小写不分
pub fn volume_named(text: &[u16]) -> Option<u8> {
    let text = String::from_utf16(text).ok()?;
    (b'A'..=b'Z').find(|&letter| volume_name(letter).eq_ignore_ascii_case(&text))
}

/// 分区的号：和 `\Device\HarddiskVolume<几>` 一样
fn number(letter: u8) -> u32 {
    u32::from(letter - b'A') + crate::names::DEVICE_NUMBER_OF_A
}

/// 一格一格往后写
#[derive(Default)]
struct Bytes(Vec<u8>);

impl Bytes {
    fn u32(mut self, values: &[u32]) -> Self {
        self.0.extend(values.iter().flat_map(|value| value.to_le_bytes()));
        self
    }
    fn u64(mut self, values: &[u64]) -> Self {
        self.0.extend(values.iter().flat_map(|value| value.to_le_bytes()));
        self
    }
    fn raw(mut self, bytes: &[u8]) -> Self {
        self.0.extend_from_slice(bytes);
        self
    }
    /// 补 0 到这么长
    fn to(mut self, length: usize) -> Self {
        self.0.resize(length.max(self.0.len()), 0);
        self
    }
}

type Answer = Result<(Status, Vec<u8>), Status>;

/// 放得下就给，放不下答 `short`
fn give(bytes: Bytes, room: usize, short: Status) -> Answer {
    if room < bytes.0.len() {
        return Err(short);
    }
    Ok((Status::SUCCESS, bytes.0))
}

impl Whole {
    /// 这个卷多大；整块盘的是盘多大
    fn size(&self) -> u64 {
        match self.which {
            Which::Volume(letter) => self.parts.iter().find(|part| part.0 == letter).map_or(0, |part| part.1),
            Which::Disk => self.disk_size(),
        }
    }

    /// Mac 上几个盘符常在同一块盘上、共用剩下的地方，都报整块盘那么大：盘就照最大的那个算
    fn disk_size(&self) -> u64 {
        (START + END + self.parts.iter().map(|part| part.1).max().unwrap_or(0)).next_multiple_of(SECTOR)
    }

    fn is_disk(&self) -> bool {
        self.which == Which::Disk
    }

    fn number(&self) -> u32 {
        match self.which {
            Which::Volume(letter) => number(letter),
            Which::Disk => 0,
        }
    }

    /// 内核里的名字（diskdev.c 的 file）
    pub fn device_name(&self) -> String {
        match self.which {
            Which::Volume(letter) => format!(r"\Device\HarddiskVolume{}", number(letter)),
            Which::Disk => r"\Device\Harddisk0\DR0".into(),
        }
    }

    /// 文档「DISK_GEOMETRY」，类型 12 是固定盘
    fn geometry(&self) -> Bytes {
        Bytes::default().u64(&[self.disk_size() / CYLINDER]).u32(&[12, 255, 63, SECTOR as u32])
    }

    /// 文档「PARTITION_INFORMATION_EX」，144 个字节
    fn partition(&self, which: Which) -> Bytes {
        const BASIC_DATA: [u8; 16] =
            [0xa2, 0xa0, 0xd0, 0xeb, 0xe5, 0xb9, 0x33, 0x44, 0x87, 0xc0, 0x68, 0xb6, 0xb7, 0x26, 0x99, 0xc7];
        const GPT: u32 = 1;
        let one = Whole { which, parts: self.parts.clone() };
        let (start, kind, id) = match which {
            Which::Volume(letter) => (START, BASIC_DATA, volume_id(letter)),
            Which::Disk => (0, [0; 16], DISK_ID),
        };
        let head = Bytes::default().u32(&[GPT, 0]).u64(&[start, one.size()]).u32(&[one.number(), 0]);
        head.raw(&kind).raw(&id).to(144)
    }

    fn layout(&self) -> Bytes {
        let head = Bytes::default().u32(&[1, self.parts.len() as u32]).raw(&DISK_ID);
        let head = head.u64(&[0x4400, self.disk_size() - 0x8600]).u32(&[0x80, 0]);
        self.parts.iter().fold(head, |all, part| all.raw(&self.partition(Which::Volume(part.0)).0))
    }

    fn performance(&self, counts: Counts) -> Bytes {
        let c = counts;
        let head = Bytes::default().u64(&[c.read, c.written, c.reading, c.writing, c.idle]);
        let head = head.u32(&[c.reads, c.writes, 0, 0]).u64(&[c.now]).u32(&[0]);
        let name = if self.is_disk() { "PhysDisk" } else { "LogiDisk" };
        head.raw(&name.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>()).to(88)
    }

    /// 答一个控制码。`counts` 只在要的时候问
    pub fn control(
        &self,
        code: u32,
        access: u32,
        input: &[u8],
        room: usize,
        counts: impl FnOnce() -> Counts,
    ) -> Answer {
        use Status as S;
        if !allowed(code, access) {
            return Err(S::ACCESS_DENIED);
        }
        let (disk, sector) = (self.is_disk(), SECTOR as u32);
        // 卷自己答的几样，放不下说的是写法不对
        let short = if disk { S::BUFFER_TOO_SMALL } else { S::INVALID_PARAMETER };
        let done = Ok((S::SUCCESS, Vec::new()));
        let bytes = Bytes::default();
        let answer = match code {
            GET_DRIVE_GEOMETRY => self.geometry(),
            GET_DRIVE_GEOMETRY_EX => {
                // 分区表的样子，后面是「探测出来的」，BIOS 的那套都是 0。放不下后一截的给前一截
                let head = self.geometry().u64(&[self.disk_size()]).u32(&[0x18, 1]).raw(&DISK_ID);
                let front = head.0.len();
                let whole = head.u32(&[0x38]).to(112);
                if (front..whole.0.len()).contains(&room) {
                    return Ok((S::SUCCESS, whole.0[..front].to_vec()));
                }
                whole
            }
            GET_LENGTH_INFO => bytes.u64(&[self.size()]),
            GET_PARTITION_INFO if disk => bytes.u64(&[0, self.size()]).to(32),
            GET_PARTITION_INFO_EX => self.partition(self.which),
            GET_DRIVE_LAYOUT_EX => self.layout(),
            IS_WRITABLE => return done,
            PERFORMANCE => return give(self.performance(counts()), room, short),
            VERIFY => return Err(S::INFO_LENGTH_MISMATCH),
            GET_DISK_ATTRIBUTES => bytes.u32(&[16, 0, 0, 0]),
            GET_CACHE_INFORMATION => bytes.u32(&[0x1_0100]).to(24),
            DISK_CHECK_VERIFY | STORAGE_CHECK_VERIFY | STORAGE_CHECK_VERIFY2 if room == 0 => return done,
            DISK_CHECK_VERIFY | STORAGE_CHECK_VERIFY | STORAGE_CHECK_VERIFY2 => bytes.u32(&[0]),
            GET_DEVICE_NUMBER => bytes.u32(&[DISK, 0, self.number()]),
            GET_HOTPLUG_INFO => bytes.u32(&[8, 0]),
            GET_MEDIA_TYPES_EX => {
                let cylinders = self.disk_size() / CYLINDER;
                bytes.u32(&[DISK, 1]).u64(&[cylinders]).u32(&[12, 255, 63, sector, 1, 0x8000_0008])
            }
            READ_CAPACITY => {
                let size = self.disk_size();
                bytes.u32(&[32, 32, sector, 0]).u64(&[size / SECTOR, size])
            }
            SCSI_GET_ADDRESS => bytes.u32(&[8, 0]),
            SMART_GET_VERSION => return Err(S::NOT_SUPPORTED),
            QUERY_PROPERTY => return self.property(input, room),
            GET_VOLUME_DISK_EXTENTS if !disk => {
                return give(bytes.u32(&[1, 0, 0, 0]).u64(&[START, self.size()]), room, short)
            }
            GET_GPT_ATTRIBUTES if !disk => return give(bytes.u64(&[0]), room, short),
            IS_CLUSTERED => return Err(S::UNSUCCESSFUL),
            QUERY_DEVICE_NAME => {
                let name: Vec<u8> = self.device_name().encode_utf16().flat_map(u16::to_le_bytes).collect();
                return counted(&name, room, short, if disk { 4 } else { 2 });
            }
            QUERY_UNIQUE_ID => {
                let Which::Volume(letter) = self.which else { return Err(S::INVALID_PARAMETER) };
                return counted(&unique_id(letter), room, short, 2);
            }
            _ => return Err(S::INVALID_DEVICE_REQUEST),
        };
        give(answer, room, S::BUFFER_TOO_SMALL)
    }

    /// 文档「IOCTL_STORAGE_QUERY_PROPERTY」。没给全的是长度不对；只问有没有的不给东西；给的地方短了至少给头，里头写着要多大
    fn property(&self, input: &[u8], room: usize) -> Answer {
        let Some((words, _)) = input.split_first_chunk::<12>() else { return Err(Status::INFO_LENGTH_MISMATCH) };
        let word = |at: usize| u32::from_le_bytes(words[at..at + 4].try_into().expect("四个字节"));
        let (id, exists) = (word(0), word(4) == 1);
        let head = |size: u32| Bytes::default().u32(&[size, size]);
        let bytes = match id {
            // STORAGE_DEVICE_DESCRIPTOR：不能拔、能排队、NVMe。名字和序号是自己写的，不拿 Mac 那块盘的
            0 => {
                let strings = b"Keainie Virtual Disk\x001.0\0KEAINIE0\0";
                let (fixed, size) = (40, 40 + strings.len() as u32);
                let head = Bytes::default().u32(&[40, size, 0x0100_0000, 0, fixed, fixed + 21, fixed + 25, 17, 0]);
                head.to(40).raw(strings)
            }
            // STORAGE_ADAPTER_DESCRIPTOR
            1 => head(32).u32(&[0x4_0000, 0x201, 3, 0x0101_0002, 0x2_0011, 0x1_0000]),
            // STORAGE_WRITE_CACHE_PROPERTY
            4 => head(28).u32(&[2, 2, 0, 2, 1]),
            // STORAGE_MINIPORT_DESCRIPTOR
            5 => head(24).u32(&[1, 0xf0_0101, 1, 0]),
            // STORAGE_ACCESS_ALIGNMENT_DESCRIPTOR：说 512，里头是 4096
            6 => head(28).u32(&[0, 0, 512, 4096, 0]),
            // DEVICE_SEEK_PENALTY_DESCRIPTOR：固态盘，不用等磁头
            7 | 15 => head(12).u32(&[0]),
            // DEVICE_TRIM_DESCRIPTOR
            8 => head(12).u32(&[1]),
            // DEVICE_LB_PROVISIONING_DESCRIPTOR
            11 => head(40).u32(&[0, 0, 0, 0, 0, 0, 0x800_0000, 0x100]),
            // DEVICE_POWER_DESCRIPTOR
            12 => head(20).to(20),
            // DEVICE_COPY_OFFLOAD_DESCRIPTOR
            13 if !exists && room != 8 => return Err(Status::DEVICE_FEATURE_NOT_SUPPORTED),
            13 => head(48),
            _ => return Err(Status::INVALID_DEVICE_REQUEST),
        };
        if exists {
            return Ok((Status::SUCCESS, Vec::new()));
        }
        // 比头还短的没问过
        if room < 8 {
            return Err(Status::BUFFER_TOO_SMALL);
        }
        // 描述盘的那份后面是字，放得下多少给多少；别的放不下就只给头
        let fits = if id == 0 || room >= bytes.0.len() { bytes.0.len().min(room) } else { 8 };
        Ok((Status::SUCCESS, bytes.0[..fits].to_vec()))
    }

    /// 给文件系统的控制码（NtFsControlFile），盘上的文件、文件夹收到的见 [`filesystem_on_a_file`]。没要读写内容的权限时打开的是设备，不经过文件系统；整块盘上没有文件系统。
    /// 锁卷、卸卷：卷上总有开着的文件。变更日志没开；NTFS 自己的表没有，直接翻它的程序会改成一个个文件夹列
    pub fn filesystem(&self, code: u32, access: u32, room: usize) -> Answer {
        const LOCK_VOLUME: u32 = 0x9_0018;
        const UNLOCK_VOLUME: u32 = 0x9_001c;
        const DISMOUNT_VOLUME: u32 = 0x9_0020;
        const IS_VOLUME_MOUNTED: u32 = 0x9_0028;
        const IS_PATHNAME_VALID: u32 = 0x9_002c;
        const GET_COMPRESSION: u32 = 0x9_003c;
        const IS_VOLUME_DIRTY: u32 = 0x9_0078;
        const ALLOW_EXTENDED_DASD_IO: u32 = 0x9_0083;
        const QUERY_USN_JOURNAL: u32 = 0x9_00f4;
        if access & (FILE_READ_DATA | FILE_WRITE_DATA | FILE_APPEND_DATA) == 0 {
            return Err(Status::INVALID_DEVICE_REQUEST);
        }
        if self.is_disk() {
            return Err(Status::INVALID_PARAMETER);
        }
        match code {
            IS_VOLUME_MOUNTED | IS_PATHNAME_VALID | ALLOW_EXTENDED_DASD_IO => Ok((Status::SUCCESS, Vec::new())),
            IS_VOLUME_DIRTY if room == 0 => Err(Status::INVALID_USER_BUFFER),
            IS_VOLUME_DIRTY => give(Bytes::default().u32(&[0]), room, Status::INVALID_PARAMETER),
            GET_COMPRESSION => Err(Status::INVALID_PARAMETER),
            LOCK_VOLUME | DISMOUNT_VOLUME => Err(Status::ACCESS_DENIED),
            UNLOCK_VOLUME => Err(Status::NOT_LOCKED),
            QUERY_USN_JOURNAL => Err(Status::JOURNAL_NOT_ACTIVE),
            _ => Err(Status::INVALID_DEVICE_REQUEST),
        }
    }
}

/// 问卷的几个控制码给了一个文件、文件夹（diskdev.c 的 folder）；不是这几个的 None
pub fn filesystem_on_a_file(code: u32) -> Option<Status> {
    Some(match code {
        0x9_0028 | 0x9_002c => Status::SUCCESS,
        0x9_0078 => Status::INVALID_PARAMETER,
        0x9_0083 => Status::ACCESS_DENIED,
        0x9_00f4 => Status::JOURNAL_NOT_ACTIVE,
        _ => return None,
    })
}

/// 卷在挂载点那里的号
fn unique_id(letter: u8) -> Vec<u8> {
    [b"DMIO:ID:".as_slice(), &volume_id(letter)].concat()
}

/// 前面带两个字节长度的（文档「MOUNTDEV_NAME」「MOUNTDEV_UNIQUE_ID」）：放不下的只给长度，说还有
fn counted(what: &[u8], room: usize, short: Status, least: usize) -> Answer {
    let bytes = [&(what.len() as u16).to_le_bytes(), what].concat();
    match room {
        _ if room >= bytes.len() => Ok((Status::SUCCESS, bytes)),
        _ if room >= least => Ok((Status::BUFFER_OVERFLOW, bytes[..least].to_vec())),
        _ => Err(short),
    }
}

const QUERY_POINTS: u32 = code(0x6d, 2, 0);

/// 挂载点那个设备：只会答「有哪些」。给的三样里写了哪样就照哪样挑（名字、卷的号、设备名），都没写是全要。
/// 每个盘符两条：`\DosDevices\C:` 和 `\??\Volume{…}`
pub fn mount_points(letters: &[u8], code: u32, input: &[u8], room: usize) -> Answer {
    const POINT: usize = 24;
    if code != QUERY_POINTS {
        return Err(Status::INVALID_DEVICE_REQUEST);
    }
    let Some((head, _)) = input.split_first_chunk::<POINT>() else { return Err(Status::INVALID_PARAMETER) };
    let asked = |at: usize| {
        let offset = u32::from_le_bytes(head[at..at + 4].try_into().expect("四个字节")) as usize;
        let length = usize::from(u16::from_le_bytes([head[at + 4], head[at + 5]]));
        match length {
            0 => Ok(None),
            _ => input.get(offset..offset + length).map(Some).ok_or(Status::INVALID_PARAMETER),
        }
    };
    let (link, id, device) = (asked(0)?, asked(8)?, asked(16)?);
    let wide = |text: &str| text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    let same = |asked: Option<&[u8]>, have: &[u8]| {
        let lower = |bytes: &[u8]| bytes.iter().map(u8::to_ascii_lowercase).collect::<Vec<_>>();
        asked.is_none_or(|asked| lower(asked) == lower(have))
    };
    let mut points = Vec::new();
    for &letter in letters {
        let name = wide(&format!(r"\Device\HarddiskVolume{}", number(letter)));
        let links = [format!(r"\DosDevices\{}:", char::from(letter)), format!(r"\??\{}", volume_name(letter))];
        for one in links.map(|one| wide(&one)) {
            if same(link, &one) && same(device, &name) && id.is_none_or(|id| id == unique_id(letter)) {
                points.push([one, unique_id(letter), name.clone()]);
            }
        }
    }
    if points.is_empty() {
        return Err(Status::OBJECT_NAME_NOT_FOUND);
    }
    let front = 8 + POINT * points.len();
    let (mut table, mut strings) = (Bytes::default(), Vec::new());
    for part in points.iter().flatten() {
        table = table.u32(&[(front + strings.len()) as u32, part.len() as u32]);
        strings.extend_from_slice(part);
    }
    let size = front + strings.len();
    let whole = Bytes::default().u32(&[size as u32, points.len() as u32]).raw(&table.0).raw(&strings);
    match room {
        // 至少放得下一条（volumes.c 的 manager）
        0..32 => Err(Status::INVALID_PARAMETER),
        _ if room < size => Ok((Status::BUFFER_OVERFLOW, whole.0[..8].to_vec())),
        _ => Ok((Status::SUCCESS, whole.0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const READ: u32 = FILE_READ_DATA;
    fn volume() -> Whole {
        Whole { which: Which::Volume(b'C'), parts: vec![(b'C', 1 << 40), (b'Z', 1 << 40)] }
    }
    fn disk() -> Whole {
        Whole { which: Which::Disk, ..volume() }
    }
    fn words(answer: Answer) -> Vec<u32> {
        answer.unwrap().1.as_chunks::<4>().0.iter().map(|word| u32::from_le_bytes(*word)).collect()
    }

    /// 多大、短了答什么（diskdev.c 的 volume、disk）
    #[test]
    fn sizes_are_those_of_windows() {
        let ask = |whole: &Whole, code, access, room| {
            whole.control(code, access, &[], room, Counts::default).map(|(status, bytes)| (status.0, bytes.len()))
        };
        for (code, volume_size, disk_size) in [
            (0x7_0000, Ok(24), Ok(24)),
            (0x7_00a0, Ok(112), Ok(112)),
            (0x7_405c, Ok(8), Ok(8)),
            (0x7_4004, Err(Status::INVALID_DEVICE_REQUEST), Ok(32)),
            (0x7_0048, Ok(144), Ok(144)),
            (0x7_0050, Ok(48 + 2 * 144), Ok(48 + 2 * 144)),
            (0x7_0024, Ok(0), Ok(0)),
            (0x7_0020, Ok(88), Ok(88)),
            (0x7_0014, Err(Status::INFO_LENGTH_MISMATCH), Err(Status::INFO_LENGTH_MISMATCH)),
            (0x7_00f0, Ok(16), Ok(16)),
            (0x7_40d4, Ok(24), Ok(24)),
            (0x2d_4800, Ok(4), Ok(4)),
            (0x2d_1080, Ok(12), Ok(12)),
            (0x2d_0c14, Ok(8), Ok(8)),
            (0x2d_0c04, Ok(40), Ok(40)),
            (0x2d_5140, Ok(32), Ok(32)),
            (0x56_0000, Ok(32), Err(Status::INVALID_DEVICE_REQUEST)),
            (0x56_0030, Err(Status::UNSUCCESSFUL), Err(Status::UNSUCCESSFUL)),
            (0x56_0038, Ok(8), Err(Status::INVALID_DEVICE_REQUEST)),
            (0x4d_0008, Ok(48), Ok(44)),
            (0x4d_0000, Ok(26), Err(Status::INVALID_PARAMETER)),
            (0x4_1018, Ok(8), Ok(8)),
            (0x7_4080, Err(Status::NOT_SUPPORTED), Err(Status::NOT_SUPPORTED)),
            (0x7_0ffc, Err(Status::INVALID_DEVICE_REQUEST), Err(Status::INVALID_DEVICE_REQUEST)),
        ] {
            assert_eq!(ask(&volume(), code, READ, 8192), volume_size.map(|size| (0, size)), "卷 {code:x}");
            assert_eq!(ask(&disk(), code, READ, 8192), disk_size.map(|size| (0, size)), "盘 {code:x}");
        }
        assert_eq!(ask(&volume(), 0x7_405c, 0, 8), Err(Status::ACCESS_DENIED));
        assert_eq!(ask(&volume(), 0x7_0000, 0, 23), Err(Status::BUFFER_TOO_SMALL));
        assert_eq!(ask(&volume(), 0x7_00a0, 0, 111), Ok((0, 56)));
        assert_eq!(ask(&volume(), 0x7_0020, 0, 87), Err(Status::INVALID_PARAMETER));
        assert_eq!(ask(&disk(), 0x7_0020, 0, 87), Err(Status::BUFFER_TOO_SMALL));
        assert_eq!(ask(&volume(), 0x2d_0800, 0, 0), Ok((0, 0)));
        assert_eq!(ask(&volume(), 0x4d_0008, 0, 47), Ok((Status::BUFFER_OVERFLOW.0, 2)));
        assert_eq!(ask(&disk(), 0x4d_0008, 0, 43), Ok((Status::BUFFER_OVERFLOW.0, 4)));
        assert_eq!(ask(&disk(), 0x4d_0008, 0, 0), Err(Status::BUFFER_TOO_SMALL));
    }

    #[test]
    fn what_a_disk_is_like() {
        let ask = |whole: &Whole, code| words(whole.control(code, READ, &[], 8192, Counts::default));
        assert_eq!(ask(&volume(), 0x2d_1080), [7, 0, 3]);
        assert_eq!(ask(&disk(), 0x2d_1080), [7, 0, 0]);
        assert_eq!(ask(&volume(), 0x56_0000), [1, 0, 0, 0, 0x740_0000, 0, 0, 0x100]);
        assert_eq!(ask(&disk(), 0x7_0000)[2..], [12, 255, 63, 512]);
        let property = |id: u32, kind: u32, given: usize, room| {
            let input: Vec<u8> = [id, kind, 0].iter().flat_map(|word| word.to_le_bytes()).collect();
            volume().control(0x2d_1400, 0, &input[..given], room, Counts::default)
        };
        assert_eq!(words(property(7, 0, 12, 8192)), [12, 12, 0]);
        assert_eq!(words(property(8, 0, 12, 8192)), [12, 12, 1]);
        assert_eq!(words(property(6, 0, 12, 8192)), [28, 28, 0, 0, 512, 4096, 0]);
        assert_eq!(words(property(0, 0, 12, 8)), [40, 74]);
        assert_eq!(property(0, 0, 12, 11).unwrap().1.len(), 11);
        assert_eq!(property(7, 1, 12, 0), Ok((Status::SUCCESS, Vec::new())));
        assert_eq!(property(7, 0, 8, 64), Err(Status::INFO_LENGTH_MISMATCH));
        assert_eq!(property(7, 0, 12, 11).unwrap().1.len(), 8);
        assert_eq!(property(13, 0, 12, 64), Err(Status::DEVICE_FEATURE_NOT_SUPPORTED));
        assert_eq!(property(22, 1, 12, 64), Err(Status::INVALID_DEVICE_REQUEST));
        let description = property(0, 0, 12, 8192).unwrap().1;
        let text = |at: usize| {
            let from = u32::from_le_bytes(description[at..at + 4].try_into().unwrap()) as usize;
            description[from..].split(|&byte| byte == 0).next().unwrap().to_vec()
        };
        assert_eq!(
            (text(16), text(20), text(24)),
            (b"Keainie Virtual Disk".to_vec(), b"1.0".to_vec(), b"KEAINIE0".to_vec())
        );
    }

    #[test]
    fn the_filesystem_answers_only_when_opened_for_data() {
        assert_eq!(volume().filesystem(0x9_0028, 0, 0), Err(Status::INVALID_DEVICE_REQUEST));
        assert_eq!(volume().filesystem(0x9_0028, READ, 0), Ok((Status::SUCCESS, Vec::new())));
        assert_eq!(volume().filesystem(0x9_0078, READ, 0), Err(Status::INVALID_USER_BUFFER));
        assert_eq!(volume().filesystem(0x9_0078, READ, 3), Err(Status::INVALID_PARAMETER));
        assert_eq!(volume().filesystem(0x9_0078, READ, 4), Ok((Status::SUCCESS, vec![0; 4])));
        assert_eq!(disk().filesystem(0x9_0028, READ, 0), Err(Status::INVALID_PARAMETER));
    }

    #[test]
    fn mount_points_by_any_of_the_three() {
        let count = |input: &[u8], room| {
            mount_points(b"CZ", 0x6d_0008, input, room).map(|(status, bytes)| (status.0, bytes[4]))
        };
        let ask = |at: usize, what: &[u8]| {
            let mut input = vec![0; 24];
            input[at] = 24;
            input[at + 4] = what.len() as u8;
            [input, what.to_vec()].concat()
        };
        let wide = |text: &str| text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        assert_eq!(count(&[0; 24], 4096), Ok((0, 4)));
        assert_eq!(count(&[0; 24], 8), Err(Status::INVALID_PARAMETER));
        assert_eq!(count(&[0; 24], 32), Ok((Status::BUFFER_OVERFLOW.0, 4)));
        assert_eq!(count(&ask(0, &wide(r"\DosDevices\c:")), 4096), Ok((0, 1)));
        assert_eq!(count(&ask(0, &wide(&format!(r"\??\{}", volume_name(b'Z')))), 4096), Ok((0, 1)));
        assert_eq!(count(&ask(8, &unique_id(b'C')), 4096), Ok((0, 2)));
        assert_eq!(count(&ask(16, &wide(r"\Device\HarddiskVolume26")), 4096), Ok((0, 2)));
        assert_eq!(count(&ask(16, &wide(r"\Device\HarddiskVolume9")), 4096), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(count(&[0; 23], 4096), Err(Status::INVALID_PARAMETER));
        // 说的比给的长
        assert_eq!(count(&ask(0, b"ab")[..25], 4096), Err(Status::INVALID_PARAMETER));
        assert_eq!(volume_name(b'C').len(), "Volume{00000000-0000-0000-0000-000000000000}".len());
        assert_eq!(volume_named(&volume_name(b'C').to_uppercase().encode_utf16().collect::<Vec<_>>()), Some(b'C'));
        assert_eq!(volume_named(&[]), None);
    }
}
