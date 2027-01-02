// SPDX-License-Identifier: LGPL-2.1-or-later
//! 读写文件的系统调用。包括 `NtWriteFile`、卷信息查询和设置前的检查，
//! 和 `NtOpenFile`、`NtCreateFile` 打开前查的参数（ADR 0158、0168）。

use crate::handles::{Handle, Handles, Opened, CURRENT_PROCESS, CURRENT_THREAD};
use crate::info::Answer;
use crate::{Event, Host, Memory, Object, Status};
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};

/// 文档「File Access Rights Constants」。
pub const FILE_READ_DATA: u32 = 0x1;
pub const FILE_WRITE_DATA: u32 = 0x2;
pub const FILE_APPEND_DATA: u32 = 0x4;
pub const FILE_READ_ATTRIBUTES: u32 = 0x80;
pub const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
pub const FILE_EXECUTE: u32 = 0x20;
/// 文档「Synchronization Object Security and Access Rights」。
pub const EVENT_MODIFY_STATE: u32 = 0x2;
pub const SYNCHRONIZE: u32 = 0x10_0000;

/// 文档「File Security and Access Rights」：通用权限对到文件的权限。
pub const FILE_GENERIC_READ: u32 = 0x12_0089;
pub const FILE_GENERIC_WRITE: u32 = 0x12_0116;
pub const FILE_GENERIC_EXECUTE: u32 = 0x12_00A0;
pub const FILE_ALL_ACCESS: u32 = 0x1F_01FF;

/// 文档「NtCreateFile」的选项。
pub const FILE_DIRECTORY_FILE: u32 = 0x1;
/// 文件夹句柄的「列里面有什么」（文档「File Access Rights Constants」；和文件的 [`FILE_READ_DATA`] 是同一位）
pub const FILE_LIST_DIRECTORY: u32 = 1;
pub const FILE_SYNCHRONOUS_IO_ALERT: u32 = 0x10;
pub const FILE_SYNCHRONOUS_IO_NONALERT: u32 = 0x20;
pub const FILE_NON_DIRECTORY_FILE: u32 = 0x40;
pub const FILE_DELETE_ON_CLOSE: u32 = 0x1000;
/// 路径最后一段是重解析点（盘上的符号链接）的，开的是它自己，不跟到那头去（文档「NtCreateFile」；CreateFile 的
/// FILE_FLAG_OPEN_REPARSE_POINT）。DeleteFile、RemoveDirectory、MoveFileEx、CreateHardLink、SetFileAttributes 都这样开，
/// 所以动的是链接，不是那头（文档「Symbolic Link Effects on File Systems Functions」，真 Windows Server 2025 上一样一样问过）
pub const FILE_OPEN_REPARSE_POINT: u32 = 0x20_0000;
/// 文档「File Attribute Constants」：是重解析点。链接自己的属性里有这一位，那头的没有
pub const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
/// 文档「Reparse Point Tags」：符号链接
pub const IO_REPARSE_TAG_SYMLINK: u32 = 0xA000_000C;

/// 同上：目录联接（`mklink /J`）、挂在文件夹上的卷
pub const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;

/// 重解析标记：不是重解析点的是 0，是的不是符号链接就是目录联接（真 Windows 的第 35、68 类、列文件夹都这样，Mklinks/junction_handle）
pub fn reparse_tag(attributes: u32, junction: bool) -> u32 {
    match (attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0, junction) {
        (false, _) => 0,
        (true, false) => IO_REPARSE_TAG_SYMLINK,
        (true, true) => IO_REPARSE_TAG_MOUNT_POINT,
    }
}
/// 文档「Standard Access Rights」
pub const DELETE: u32 = 0x1_0000;

/// 文档「NtCreateFile」的 CreateDisposition：有的时候、没有的时候各怎么做。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disposition {
    /// 0：有就换成新的，没有就建
    Supersede,
    /// 1：有才打开
    Open,
    /// 2：没有才建
    Create,
    /// 3：有就打开，没有就建
    OpenIf,
    /// 4：有就清空，没有不建
    Overwrite,
    /// 5：有就清空，没有就建
    OverwriteIf,
}

/// 成功时 IO_STATUS_BLOCK 的 Information（文档「NtCreateFile」）
pub const FILE_SUPERSEDED: u64 = 0;
pub const FILE_OPENED: u64 = 1;
pub const FILE_CREATED: u64 = 2;
pub const FILE_OVERWRITTEN: u64 = 3;

/// 查过的建文件参数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Create {
    pub open: Open,
    pub disposition: Disposition,
    /// 带了 FILE_DELETE_ON_CLOSE：最后一个句柄关上时删掉
    pub delete_on_close: bool,
}

/// `NtCreateFile` 的参数（tools/nt-answers/q_create.h，ADR 0168），在 [`open_options`] 查的以外：
/// - disposition 大于 5：C000000D（/bad_disposition）；
/// - 要文件夹的只能建、打开、没有就建（文档这么写；FILE_OVERWRITE、FILE_SUPERSEDE 量过，/overwrite_folder、/supersede_folder）：C000000D；
/// - FILE_DELETE_ON_CLOSE 要有 DELETE 权限（文档这么写，/delete_on_close_without_delete）：C000000D。
///
/// 这几样和 [`open_options`] 里的谁先没问过。
pub fn create_options(access: u32, share: u32, options: u32, disposition: u32) -> Result<Create, Status> {
    let open = open_options(access, share, options)?;
    let disposition = match disposition {
        0 => Disposition::Supersede,
        1 => Disposition::Open,
        2 => Disposition::Create,
        3 => Disposition::OpenIf,
        4 => Disposition::Overwrite,
        5 => Disposition::OverwriteIf,
        _ => return Err(Status::INVALID_PARAMETER),
    };
    let folder_ok = matches!(disposition, Disposition::Create | Disposition::Open | Disposition::OpenIf);
    if open.want == Want::Folder && !folder_ok {
        return Err(Status::INVALID_PARAMETER);
    }
    let delete_on_close = options & FILE_DELETE_ON_CLOSE != 0;
    if delete_on_close && open.access & DELETE == 0 {
        return Err(Status::INVALID_PARAMETER);
    }
    Ok(Create { open, disposition, delete_on_close })
}

/// 找到以后要做的。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// 打开有的，`empty` 时清空
    Open { empty: bool },
    /// 建一个新的
    Make,
}

/// 有没有（有的话是不是文件夹）和 disposition 定了做什么、成功时 Information 是什么（q_create.h）：
/// - 有：FILE_CREATE 是 C0000035，文件、文件夹都一样（/create_again、/create_file_over_folder、/create_folder_over_file）；
///   打开、没有就建是打开（FILE_OPENED，/open_if）；清空的两种和换新的清空文件（FILE_OVERWRITTEN、FILE_SUPERSEDED，
///   /overwrite_empties、/supersede_empties），碰到文件夹是 C0000035（/overwrite_existing_folder、/overwrite_if_existing_folder、
///   /supersede_existing_folder）。
/// - 没有：打开、清空是 C0000034（/open_missing、/overwrite_missing），别的都建（FILE_CREATED，/open_if_missing 这些）。
///
/// 要文件给了文件夹、要文件夹给了文件，在打开时查（[`open_options`] 的 `want`）。
pub fn decide(disposition: Disposition, existing: Option<bool>) -> Result<(Action, u64), Status> {
    use Disposition::*;
    match (existing, disposition) {
        (Some(_), Create) => Err(Status::OBJECT_NAME_COLLISION),
        (Some(_), Open | OpenIf) => Ok((Action::Open { empty: false }, FILE_OPENED)),
        (Some(true), Overwrite | OverwriteIf | Supersede) => Err(Status::OBJECT_NAME_COLLISION),
        (Some(false), Overwrite | OverwriteIf) => Ok((Action::Open { empty: true }, FILE_OVERWRITTEN)),
        (Some(false), Supersede) => Ok((Action::Open { empty: true }, FILE_SUPERSEDED)),
        (None, Open | Overwrite) => Err(Status::OBJECT_NAME_NOT_FOUND),
        (None, Create | OpenIf | OverwriteIf | Supersede) => Ok((Action::Make, FILE_CREATED)),
    }
}

/// 路径最后是一个指着文件、那头还没有的链接，要的又是文件夹：建新的答 C0000035，别的 C0000103（真 Windows Server 2025：
/// 链接自己是文件，先比的是它）。不要文件夹的照没有办（[`decide`]），建就建在链接那头
pub fn dangling(want: Want, disposition: Disposition) -> Result<(), Status> {
    match (want, disposition) {
        (Want::Folder, Disposition::Create) => Err(Status::OBJECT_NAME_COLLISION),
        (Want::Folder, _) => Err(Status::NOT_A_DIRECTORY),
        _ => Ok(()),
    }
}

/// 文档列到的选项都在低 24 位，再往上的不认识
const KNOWN_OPTIONS: u32 = 0x00FF_FFFF;
/// 文档「NtCreateFile」的共享方式：FILE_SHARE_READ、FILE_SHARE_WRITE、FILE_SHARE_DELETE
const KNOWN_SHARE: u32 = 0x7;

/// 程序要打开的是什么。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Want {
    Either,
    /// 带了 FILE_DIRECTORY_FILE
    Folder,
    /// 带了 FILE_NON_DIRECTORY_FILE
    File,
}

/// 查过的打开参数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Open {
    /// 通用权限换成了文件的权限
    pub access: u32,
    /// 带了 FILE_SYNCHRONOUS_IO_*：系统替程序记当前位置
    pub keeps_position: bool,
    pub want: Want,
    /// 共享方式（FILE_SHARE_READ、_WRITE、_DELETE，查过只有这三位）：和别的打开合不合得来见 [`crate::share`]（ADR 0245）
    pub share: u32,
    /// 查打开方式（第 16 类）答的：选项里的 [`MODE_BITS`] 那几位（ADR 0294）
    pub mode: u32,
}

/// 第 16 类（FileModeInformation，ADR 0294）答的是打开时给的这几位：写穿（2）、只顺着读（4）、不经缓存（8）、
/// 两种同步（0x10、0x20）。随机访问（0x800）、关掉时删除（0x1000）、不是文件夹、按重解析点开都不报（/mode_values、/mode_delete_on_close）
pub const MODE_BITS: u32 = 0x3e;

/// 打开文件前先查参数（tools/nt-answers/q_open.h）：两种都要（/both_kinds）、同步却没要 SYNCHRONIZE（/sync_without_synchronize，
/// 文档也这么说；看的是程序给的原样，GENERIC_READ 换出来的不算）、不认识的选项（/bad_option）、不认识的共享方式（/bad_share）都是 C000000D。
/// 共享方式这里只查认不认识；和已经开着的合不合得来，宿主打开时照 [`crate::share`] 查（ADR 0245）。
pub fn open_options(access: u32, share: u32, options: u32) -> Result<Open, Status> {
    let sync = options & (FILE_SYNCHRONOUS_IO_ALERT | FILE_SYNCHRONOUS_IO_NONALERT) != 0;
    let both = options & FILE_DIRECTORY_FILE != 0 && options & FILE_NON_DIRECTORY_FILE != 0;
    if options & !KNOWN_OPTIONS != 0 || share & !KNOWN_SHARE != 0 || both || (sync && access & SYNCHRONIZE == 0) {
        return Err(Status::INVALID_PARAMETER);
    }
    let want = if options & FILE_DIRECTORY_FILE != 0 {
        Want::Folder
    } else if options & FILE_NON_DIRECTORY_FILE != 0 {
        Want::File
    } else {
        Want::Either
    };
    Ok(Open { access: file_access(access), keeps_position: sync, want, share, mode: options & MODE_BITS })
}

/// 通用权限换成文件的权限（文档「File Security and Access Rights」）。MAXIMUM_ALLOWED（0x2000000）换成文件的全部权限：
/// GitHub 上真 Windows 要它开的句柄，查权限（第 8 类）答 0x1F01FF（/access_values 的 maximum，ADR 0294）。
/// 只读的文件真 Windows 给的会少一些，那种还没问过
pub fn file_access(access: u32) -> u32 {
    const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
    let mut specific = access & 0x0FFF_FFFF & !MAXIMUM_ALLOWED;
    if access & MAXIMUM_ALLOWED != 0 {
        specific |= FILE_ALL_ACCESS;
    }
    for (generic, rights) in [
        (0x8000_0000, FILE_GENERIC_READ),
        (0x4000_0000, FILE_GENERIC_WRITE),
        (0x2000_0000, FILE_GENERIC_EXECUTE),
        (0x1000_0000, FILE_ALL_ACCESS),
    ] {
        if access & generic != 0 {
            specific |= rights;
        }
    }
    specific
}

/// 文档「NtWriteFile」：位置写成这两个数时有特别的意思。
const END_OF_FILE: i64 = -1;
const CURRENT_POSITION: i64 = -2;

/// 真的把字节写出去的那一层。要么全写完，要么说明为什么没写成。
///
/// 当前位置由它记，不在这里另记一份：从终端的 `>` 接过来的文件，位置是和别的程序共用的。
pub trait Storage {
    /// 写在当前位置，当前位置跟着走。管道和控制台只用这个。
    fn write_here(&self, data: u64, len: u32) -> Result<(), Status>;
    /// 流设备可以另接控制台的字节接口，普通文件读写不必查是哪一种设备。
    fn write_stream(&self, _stream: Stream, data: u64, len: u32) -> Result<(), Status> {
        self.write_here(data, len)
    }
    /// 写在 `at`，不动当前位置。
    fn write_at(&self, data: u64, len: u32, at: u64) -> Result<(), Status>;
    /// 写在末尾，找末尾和写要一气呵成；当前位置到新的末尾。同一个文件不会同时叫两次。
    fn append(&self, data: u64, len: u32) -> Result<(), Status>;
    fn set_position(&self, at: u64);
    /// 当前位置（查文件读写到哪了，ADR 0177）。管道、控制台这种没有位置的答 0
    fn position(&self) -> u64;
    /// 从当前位置读进 `into`，当前位置跟着走。返回读到多少；普通文件读不满只因为到了末尾，0 就是在末尾。
    fn read_here(&self, into: u64, len: u32) -> Result<u32, Status>;
    /// 流设备可以另接控制台的字节接口，普通文件读写不必查是哪一种设备。
    fn read_stream(&self, _stream: Stream, into: u64, len: u32) -> Result<u32, Status> {
        self.read_here(into, len)
    }
    /// 从 `at` 读，不动当前位置。
    fn read_at(&self, into: u64, len: u32, at: u64) -> Result<u32, Status>;
    /// piperoot.c 的 device：打开的是 \Device\NamedPipe 本身，和根目录、管道两端不同。
    fn is_pipe_device(&self) -> bool {
        false
    }
    /// 命名管道建实例的那一端，还没人连上（ADR 0173）：读、写都答 C00000B3
    fn listening(&self) -> bool {
        false
    }
    /// 看一眼管道里的数据、不取走（FSCTL_PIPE_PEEK，ADR 0180）：现在能读多少、对面关了没有，开头最多 `len` 个字节抄到 `into`。
    /// 只有管道会叫到。
    fn peek(&self, _into: u64, _len: u32) -> Result<crate::control::Peeked, Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// Wait/peek_other：同步查看先等同一端的读。状态块用来认等待的请求。
    fn before_peek(&self, _iosb: u64) -> Result<(), Status> {
        Ok(())
    }
    /// 存在文件上的安全描述符（挨着放的样子）；没存过、这种没有的是 `None`
    fn security(&self) -> Option<Vec<u8>> {
        None
    }
    /// 存一份，下次打开、别的程序打开都看得见
    fn set_security(&self, _descriptor: &[u8]) -> Result<(), Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 开着的是目录联接自己
    fn is_junction(&self) -> bool {
        false
    }
    /// Mac 这一边这个用户能不能写它（不是问这次打开给没给）
    fn is_writable(&self) -> bool {
        true
    }
    /// 是盘的根（`C:\`）的，答是哪一种盘
    fn drive_root(&self) -> Option<Drive> {
        None
    }
    /// 第 51 类 FileIsRemoteDeviceInformation，查已打开的文件或目录所在的设备。
    fn is_remote(&self) -> Result<bool, Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 查文件的标准信息（第 5 类）。问过的只有普通文件、文件夹（第四十一批）；别的先答「还没做」。
    fn standard(&self) -> Result<Standard, Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 第 54 类 FILE_STANDARD_LINK_INFORMATION：第 5 类那份（链接数是还能用的），再是一共几个名字，待删的也算
    fn standard_link(&self) -> Result<(Standard, u32), Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 查文件的基本信息（第 4 类，文档「FILE_BASIC_INFORMATION」）：4 个时间、属性，再是 4 个字节的 0，一共 40 个字节。
    /// 管道、控制台这种还没问过，答「还没做」。
    fn basic(&self) -> Result<[u8; 40], Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 锁一段（[`crate::lock`]，ADR 0242）：冲突答 C0000055，不等。只有盘上的普通文件做了，别的答「还没做」
    fn lock(&self, _start: u64, _length: u64, _key: u32, _exclusive: bool) -> Result<(), Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 解开一把起点、长度、键都一样的；没有答 C000007E
    fn unlock(&self, _start: u64, _length: u64, _key: u32) -> Result<(), Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 文件身上的流，文件本身的那条在最前面，文件夹没有那条（第 22 类，ADR 0402）
    fn streams(&self) -> Result<Vec<crate::stream::Listed>, Status> {
        Err(Status::NOT_IMPLEMENTED)
    }

    /// 写到盘上（NtFlushBuffersFile，ADR 0242）：程序写过的真到了盘上才回来。只有盘上的普通文件做了
    fn flush(&self) -> Result<(), Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 把文件尾改成 `end`（第 20 类，ADR 0243）：变长补的读出来是 0，变短截掉，当前位置不动；
    /// 这个文件有 section 时不许变短（C0000243）。只有盘上的普通文件做了
    fn set_end(&self, end: u64) -> Result<(), Status> {
        let _ = end;
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 把分配量改成 `size`（第 19 类，ADR 0243）：照簇往上取整，取整以后比文件尾小才把文件尾截到那里，别的不动
    fn set_allocation(&self, size: u64) -> Result<(), Status> {
        let _ = size;
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 这个文件所在的卷有多大、还剩多少（NtQueryVolumeInformationFile 第 3、7 类，ADR 0250）。只有盘上的文件、文件夹做了
    fn capacity(&self) -> Result<Capacity, Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 文件号和它所在的卷（第 6、59、68、18 类，卷的第 1 类，ADR 0294）。只有盘上的文件、文件夹做了
    fn identity(&self) -> Result<Identity, Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 是不是稀疏文件（FSCTL_SET_SPARSE）
    fn set_sparse(&self, _on: bool) -> Result<(), Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 把 `[from, to)` 清成 0（FSCTL_SET_ZERO_DATA），越过文件尾的不管，文件不变长
    fn zero(&self, _from: u64, _to: u64) -> Result<(), Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// `[from, to)` 里有数据的头 `most` 段（起点、长度），不到文件尾以后。会借用当前位置，经 [`File::in_turn`] 叫
    fn allocated(&self, _from: u64, _to: u64, _most: usize) -> Result<Vec<(u64, u64)>, Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 真占多少（第 28 类）：不稀疏的就是文件长度。会借用当前位置，同上
    fn compressed_size(&self) -> Result<u64, Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 第 6 类的内部号
    fn internal_number(&self) -> Result<u64, Status> {
        Ok(self.identity()?.file)
    }
    /// 设成关掉时删除、或者取消（第 13、64 类，ADR 0249），规矩见 [`dispose`]。只有盘上的文件、文件夹做了
    fn dispose(&self, _how: Dispose) -> Result<(), Status> {
        Err(Status::NOT_IMPLEMENTED)
    }

    /// 打开时带的 FILE_DELETE_ON_CLOSE 还算不算（[`Disposing::OnClose`]）；没带的，设成算的答 C00000BB，不算的成功、什么都不改
    fn delete_on_close(&self, delete: bool) -> Result<(), Status> {
        if delete {
            Err(Status::NOT_SUPPORTED)
        } else {
            Ok(())
        }
    }
    /// 设基本信息（第 4 类「设」，ADR 0251），规矩见 [`set_basic`]。只有盘上的文件、文件夹做了
    fn set_basic(&self, _how: SetBasic) -> Result<(), Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 文件夹里现在有的，包括 `.`、`..`，不用排序（列文件夹，[`crate::listing`]）。只有文件夹会叫到。
    /// ADR 0306：只交 `keep` 选中的名字，含点名和挂载点。游标不会再筛一遍。
    fn entries(&self, _keep: &crate::listing::Filter<'_>) -> Result<Vec<crate::listing::Entry>, Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 文件夹里肯定没有叫 `name` 的（不分大小写）：true 的话列文件夹不用读（按确切名字查、名字还不存在的时候）。
    /// 说不准就答 false，照旧读
    fn surely_missing(&self, _name: &[u16]) -> bool {
        false
    }
}

/// 文档「FILE_STANDARD_INFORMATION」：分配量、文件尾、链接数、待删、是不是文件夹。
/// 第四十一批的真 Windows：8 字节的文件分配量 0x1000、文件尾 8、1 个链接；文件夹 0、0、1 个链接；两种都不待删。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Standard {
    pub allocation: u64,
    pub end_of_file: u64,
    pub links: u32,
    pub delete_pending: bool,
    pub directory: bool,
}

impl Standard {
    /// 写满 24 个字节，最后 2 个补齐的是 0（/standard_file 的 touched=18、tail=zero）
    pub fn bytes(&self) -> [u8; 24] {
        let mut out = [0; 24];
        out[0..8].copy_from_slice(&self.allocation.to_le_bytes());
        out[8..16].copy_from_slice(&self.end_of_file.to_le_bytes());
        out[16..20].copy_from_slice(&self.links.to_le_bytes());
        out[20] = self.delete_pending.into();
        out[21] = self.directory.into();
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 能按位置写的普通文件。`keeps_position`：打开时带了 FILE_SYNCHRONOUS_IO_*，系统替程序记当前位置
    Disk { keeps_position: bool },
    /// 管道和控制台：只能一个接一个往后写
    Stream(Stream),
    /// 文件夹：不能写（NtOpenFile/write_folder）
    Folder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    Pipe,
    /// 控制台（Mac 的终端）的一端：标准输入是输入端，别的是输出端（[`crate::console`]）
    Console(crate::console::End),
    /// NUL 设备：写什么都收
    Null,
    /// 设备 `\\.\Nsi`（[`crate::adapters`]）：只收控制码，读写不行
    Network,
    /// 当设备打开的盘（`disk`）或者卷（[`crate::control::whole`]）：只收控制码，上面的原始内容不给读写
    Drive {
        disk: bool,
    },
}

impl Kind {
    /// FILE_FS_DEVICE_INFORMATION 的两项：设备类型、特性（NtQueryVolumeInformationFile/device_disk、device_pipe_*、device_console）。
    /// 类型的名字见文档「Specifying Device Types」：7 是磁盘，0x11 是命名管道，0x50 是控制台。
    /// 特性是量到的：0x20000 三种都有，磁盘还多 0x20（文档「FILE_FS_DEVICE_INFORMATION」叫它 FILE_DEVICE_IS_MOUNTED）。
    pub fn device(self) -> (u32, u32) {
        match self {
            // 文件夹也是磁盘（NtOpenFile/folder_device）
            Kind::Disk { .. } | Kind::Folder => (0x7, 0x2_0020),
            Kind::Stream(Stream::Pipe) => (0x11, 0x2_0000),
            Kind::Stream(Stream::Console(_)) => (0x50, 0x2_0000),
            // NtQueryVolumeInformationFile/device_null：0x15 是 NUL，特性 0x100（ADR 0157）
            Kind::Stream(Stream::Null) => (0x15, 0x100),
            // 0x12 是 FILE_DEVICE_NETWORK（Adapters/device_numbers_*），GetFileType 答「不知道」（device_type_*）
            Kind::Stream(Stream::Network) => (0x12, 0x100),
            // diskdev.c 的 file
            Kind::Stream(Stream::Drive { disk: false }) => (0x7, 0x2_0020),
            Kind::Stream(Stream::Drive { disk: true }) => (0x7, 0x4_0120),
        }
    }
}

pub struct File<S> {
    storage: S,
    kind: Kind,
    /// 用到当前位置或者末尾的，一次一个
    turn: Mutex<()>,
    /// 文件夹列到哪了（NtQueryDirectoryFile）
    listing: Mutex<crate::listing::Cursor>,
    /// 打开时给的 [`MODE_BITS`] 那几位（第 16 类，ADR 0294）。复制的句柄是同一个文件对象，答的一样
    mode: u32,
    /// 关联的 IO 完成端口、通知方式（v5-22）。挂着的读写拿着它，不拿着文件：最后一个句柄关了文件照样关
    completion: std::sync::Arc<crate::completion::Completion>,
    /// 文件对象自己触发了没有（文档「Synchronous and Asynchronous I/O」：没给事件的异步读写可以等文件的句柄）：
    /// 平时触发着，有读写挂着时不触发，做完又触发
    signal: std::sync::Arc<crate::Event>,
    /// 管道、控制台的安全描述符，跟着这一个文件对象；盘上的存在文件上（[`Storage::security`]）
    pub(crate) security: crate::security::Secured,
    /// 读写的优先级（第 43 类），只记着
    hint: AtomicU8,
    /// 同步打开的管道、控制台、NUL 的当前位置：只有设位置改它，读写不推（devfile.c）。盘上的由 [`Storage`] 记
    at: AtomicU64,
}

impl<S> File<S> {
    pub fn new(storage: S, kind: Kind) -> File<S> {
        File {
            storage,
            kind,
            turn: Mutex::default(),
            listing: Mutex::default(),
            mode: 0,
            completion: Default::default(),
            signal: std::sync::Arc::new(crate::Event::new(false, true)),
            security: Default::default(),
            hint: AtomicU8::new(NORMAL_HINT),
            at: AtomicU64::new(0),
        }
    }
    /// 有异步读写没做完（真）、做完了（假，等这个句柄的要自己叫醒，[`crate::wait::changed`]）
    pub fn set_busy(&self, busy: bool) {
        if busy {
            self.signal.reset();
        } else {
            self.signal.set();
        }
    }
    /// 控制台的话当输入端（标准输入，[`crate::console`]）；别的不变
    #[must_use]
    pub fn as_console_input(mut self) -> File<S> {
        if let Kind::Stream(Stream::Console(_)) = self.kind {
            self.kind = Kind::Stream(Stream::Console(crate::console::End::Input));
        }
        self
    }
    /// 记上打开方式（[`Open::mode`]）
    #[must_use]
    pub fn with_mode(mut self, mode: u32) -> File<S> {
        self.mode = mode & MODE_BITS;
        self
    }
    /// 文档「Console Input Buffer」：同一队列的输入句柄等同一个事件。
    pub fn with_signal(mut self, signal: std::sync::Arc<crate::Event>) -> Self {
        self.signal = signal;
        self
    }

    /// 关联的 IO 完成端口（v5-22）
    pub fn completion(&self) -> &std::sync::Arc<crate::completion::Completion> {
        &self.completion
    }
    /// 文件对象自己的触发状态
    pub fn signal(&self) -> &std::sync::Arc<crate::Event> {
        &self.signal
    }
    pub fn mode(&self) -> u32 {
        self.mode
    }
    pub fn is_disk(&self) -> bool {
        matches!(self.kind, Kind::Disk { .. })
    }
    /// 盘上的文件、文件夹（管道、控制台、NUL 不是）
    pub fn is_on_disk(&self) -> bool {
        !matches!(self.kind, Kind::Stream(_))
    }
    pub fn is_folder(&self) -> bool {
        matches!(self.kind, Kind::Folder)
    }
    /// 同步打开的流：当前位置由系统替程序记着，不问设备（devfile.c 的 null、pipe、named）
    fn keeps_stream_position(&self) -> bool {
        !self.is_on_disk() && self.mode & (FILE_SYNCHRONOUS_IO_ALERT | FILE_SYNCHRONOUS_IO_NONALERT) != 0
    }
    /// 列文件夹的进度，一次一个人列
    pub fn listing(&self) -> std::sync::MutexGuard<'_, crate::listing::Cursor> {
        self.listing.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub fn storage(&self) -> &S {
        &self.storage
    }
    /// 做的时候没有别的读写在用当前位置
    pub(crate) fn in_turn<T>(&self, work: impl FnOnce(&S) -> T) -> T {
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        work(&self.storage)
    }
    /// 拿走里头的，重新包
    pub fn into_storage(self) -> S {
        self.storage
    }
    pub fn kind(&self) -> Kind {
        self.kind
    }
}

/// `NtWriteFile` 的参数。地址都是程序给的原值，没有检查过；没给的是 0。
#[derive(Debug, Clone, Copy)]
pub struct Write {
    pub file: Handle,
    pub event: Handle,
    pub io_status_block: u64,
    pub data: u64,
    pub length: u32,
    pub byte_offset: u64,
}

/// `NtWriteFile`。文档「NtWriteFile function (ntifs.h)」；各项检查的先后文档没写，照真 Windows 的答案。
///
/// 成功时返回写了多少字节和要触发的事件：由调用的人先写 IO_STATUS_BLOCK、再触发（等着事件的线程醒来就看那里）；出错时那里一个字节都不动
/// （NtWriteFile/closed_leaves_iosb、null_buffer_leaves_iosb；后一题一台 Windows 11 桌面机会写，这里照服务器版）。异步的、带 APC 的还没做。
pub fn write<H: Host>(handles: &Handles<Object<H>>, memory: &impl Memory, call: Write) -> Result<u32, Status> {
    let (length, event) = write_found(handles.get(call.file).as_ref().map_err(|e| *e), handles, memory, call)?;
    if let Some(event) = event {
        event.set();
    }
    Ok(length)
}

/// 同 [`write`]，句柄已经查过了（`found`）：查一次要拿锁、加减一次计数，读写是最常走的路，一次调用只查一遍
pub fn write_found<H: Host>(
    found: Result<&Opened<Object<H>>, Status>,
    handles: &Handles<Object<H>>,
    memory: &impl Memory,
    call: Write,
) -> Result<(u32, Option<Arc<crate::Event>>), Status> {
    let Opened { object, access } = found?;
    let Object::File(file) = object else { return Err(Status::OBJECT_TYPE_MISMATCH) };
    let (event, at) = check_write(handles, memory, file, *access, call)?;
    // 管道还没人连上（NtCreateNamedPipeFile/write_listening）
    if file.storage().listening() {
        return Err(Status::PIPE_LISTENING);
    }
    file.write(memory, call.data, call.length, at)?;
    Ok((call.length, event))
}

/// [`write`] 动手以前的检查：做完要触发的事件、写在哪。管道自己收发（底座的命名管道），也先过这里
pub fn check_write<H: Host>(
    handles: &Handles<Object<H>>,
    memory: &impl Memory,
    file: &File<H::File>,
    access: u32,
    call: Write,
) -> Result<(Option<Arc<Event>>, Place), Status> {
    // 管道的 0x4 是「再开一个同名管道」，不是追加（NtWriteFile/pipe_append_only）
    let enough = match file.kind {
        Kind::Disk { .. } => FILE_WRITE_DATA | FILE_APPEND_DATA,
        Kind::Stream(_) => FILE_WRITE_DATA,
        // 往文件夹写：C0000010（NtOpenFile/write_folder，句柄有写的权限）。和别的检查谁先没问过
        Kind::Folder => return Err(Status::INVALID_DEVICE_REQUEST),
    };
    if access & enough == 0 {
        return Err(Status::ACCESS_DENIED);
    }
    // IO_STATUS_BLOCK 在 64 位程序里是两个 8 字节
    if !memory.can_write(call.io_status_block, 16) {
        return Err(Status::ACCESS_VIOLATION);
    }
    let offset = match call.byte_offset {
        0 => None,
        at => Some(memory.read_i64(at).ok_or(Status::ACCESS_VIOLATION)?),
    };
    let event = match call.event {
        0 => None,
        handle => match handles.get(handle)? {
            Opened { object: Object::Event(_), access } if access & EVENT_MODIFY_STATE == 0 => {
                return Err(Status::ACCESS_DENIED)
            }
            Opened { object: Object::Event(event), .. } => Some(event),
            _ => return Err(Status::OBJECT_TYPE_MISMATCH),
        },
    };
    // 只有「追加」权限的，给的位置不算数，连不合规矩的也不管（NtWriteFile/append_only_negative_offset）
    let at = if access & FILE_WRITE_DATA == 0 { Some(END_OF_FILE) } else { offset };
    let at = match at {
        None | Some(CURRENT_POSITION) if file.kind == (Kind::Disk { keeps_position: false }) => {
            return Err(Status::INVALID_PARAMETER)
        }
        None | Some(CURRENT_POSITION) => Place::Current,
        Some(END_OF_FILE) => Place::End,
        Some(at) => Place::At(u64::try_from(at).map_err(|_| Status::INVALID_PARAMETER)?),
    };
    Ok((event, at))
}

/// `NtReadFile` 的参数，和 [`Write`] 一样；`buffer` 是读进去的地方。
#[derive(Debug, Clone, Copy)]
pub struct Read {
    pub file: Handle,
    pub event: Handle,
    pub io_status_block: u64,
    pub buffer: u64,
    pub length: u32,
    pub byte_offset: u64,
}

/// `NtReadFile` 读完了（读到末尾也算）：IO_STATUS_BLOCK 写 `status` 和 `got`，调用答 `answer`。
#[derive(Debug)]
pub struct Done {
    pub status: Status,
    pub got: u32,
    pub answer: Status,
    /// 写好 IO_STATUS_BLOCK 以后要触发的，同 [`write()`]
    pub event: Option<Arc<crate::Event>>,
}

/// `NtReadFile`。文档「NtReadFile function (ntifs.h)」；各项检查的先后文档没写，照真 Windows 的答案（tools/nt-answers/q_read.h）：
/// 1. 句柄：关了的 C0000008，不是文件 C0000024，不能读 C0000022，排在坏地址前面（/closed_null_buffer、/write_only_null_buffer）；
/// 2. 地址：IO_STATUS_BLOCK、位置、放数据的地方有一处碰不了就是 C0000005，排在坏事件前面（/bad_event_null_buffer）；
///    放数据的地方只要有一个字节不能写就一个字节都不读（/half_writable）；
/// 3. 事件（/bad_event、/event_is_a_file、/event_only_for_waiting），排在位置的值前面（/bad_event_negative_offset）；
/// 4. 位置的值：-2 是当前位置，别的负数（文件末尾 -1 也是）C000000D；没让系统记位置的不给位置也是 C000000D。
///
/// 出错时 IO_STATUS_BLOCK 一个字节都不动，见 [`Done`]。管道、控制台、文件夹还没问过。
pub fn read<H: Host>(handles: &Handles<Object<H>>, memory: &impl Memory, call: Read) -> Result<Done, Status> {
    let done = read_found(handles.get(call.file).as_ref().map_err(|e| *e), handles, memory, call)?;
    if let Some(event) = &done.event {
        event.set();
    }
    Ok(done)
}

/// 同 [`read`]，句柄已经查过了（`found`），见 [`write_found`]
pub fn read_found<H: Host>(
    found: Result<&Opened<Object<H>>, Status>,
    handles: &Handles<Object<H>>,
    memory: &impl Memory,
    call: Read,
) -> Result<Done, Status> {
    // 进程的伪句柄不是文件（/current_process_as_file）；线程的没问过，照同一个道理。
    // 写文件不一样，答「句柄不对」（NtWriteFile/current_process_as_file）
    if matches!(call.file, CURRENT_PROCESS | CURRENT_THREAD) {
        return Err(Status::OBJECT_TYPE_MISMATCH);
    }
    let Opened { object, access } = found?;
    let Object::File(file) = object else { return Err(Status::OBJECT_TYPE_MISMATCH) };
    let (event, place) = check_read(handles, memory, file, *access, call)?;
    // 管道还没人连上（NtCreateNamedPipeFile/read_listening）
    if file.storage().listening() {
        return Err(Status::PIPE_LISTENING);
    }
    let got = file.read(call.buffer, call.length, place)?;
    // 管道一个字节都没读到，是另一端关了、里面也空了：C000014B，IO_STATUS_BLOCK 不动（NtCreateNamedPipeFile/read_broken）。
    // 控制台、NUL 读到 0 个答什么还没问过，和文件一样
    if got == 0 && call.length != 0 && file.kind == Kind::Stream(Stream::Pipe) {
        return Err(Status::PIPE_BROKEN);
    }
    // 一个字节都没读到就是到了末尾：照样写 IO_STATUS_BLOCK、触发事件，当前位置不动（/at_end、/at_end_event、/past_end_offset）。
    // 读 0 个字节不算，在末尾也成功；什么都没读，给了位置也不动当前位置（/zero_at_end、/zero_at_start、/null_buffer_zero）
    let status = if got == 0 && call.length != 0 { Status::END_OF_FILE } else { Status::SUCCESS };
    // 异步打开的（没让系统记位置）读完了也答「还没做完」，结果已经写好（/no_position_at_offset）；读到末尾也是，
    // 末尾的结果在 IO_STATUS_BLOCK 和完成端口的包里（IoCompletion/file_read_eof 答 997，包里是 C0000011）
    let answer = match (status, file.kind) {
        (Status::SUCCESS | Status::END_OF_FILE, Kind::Disk { keeps_position: false }) => Status::PENDING,
        _ => status,
    };
    Ok(Done { status, got, answer, event })
}

/// [`read`] 动手以前的检查，同 [`check_write`]
pub fn check_read<H: Host>(
    handles: &Handles<Object<H>>,
    memory: &impl Memory,
    file: &File<H::File>,
    access: u32,
    call: Read,
) -> Result<(Option<Arc<Event>>, Place), Status> {
    if access & FILE_READ_DATA == 0 {
        return Err(Status::ACCESS_DENIED);
    }
    // IO_STATUS_BLOCK 在 64 位程序里是两个 8 字节
    if !memory.can_write(call.io_status_block, 16) || !memory.can_write(call.buffer, call.length as usize) {
        return Err(Status::ACCESS_VIOLATION);
    }
    let offset = match call.byte_offset {
        0 => None,
        at => Some(memory.read_i64(at).ok_or(Status::ACCESS_VIOLATION)?),
    };
    let event = match call.event {
        0 => None,
        handle => match handles.get(handle)? {
            Opened { object: Object::Event(_), access } if access & EVENT_MODIFY_STATE == 0 => {
                return Err(Status::ACCESS_DENIED)
            }
            Opened { object: Object::Event(event), .. } => Some(event),
            _ => return Err(Status::OBJECT_TYPE_MISMATCH),
        },
    };
    let place = match (file.kind, offset) {
        (Kind::Folder, _) => return Err(Status::INVALID_DEVICE_REQUEST),
        // -2 以外的负数都不行，管道也一样（NtCreateNamedPipeFile/read_negative_offset）
        (_, Some(at)) if at < 0 && at != CURRENT_POSITION => return Err(Status::INVALID_PARAMETER),
        // 管道、控制台：给的位置不算数（NtCreateNamedPipeFile/read_offset）
        (Kind::Stream(_), _) => Place::Current,
        (Kind::Disk { keeps_position: false }, None | Some(CURRENT_POSITION)) => return Err(Status::INVALID_PARAMETER),
        (Kind::Disk { .. }, None | Some(CURRENT_POSITION)) => Place::Current,
        (Kind::Disk { .. }, Some(at)) => Place::At(u64::try_from(at).map_err(|_| Status::INVALID_PARAMETER)?),
    };
    Ok((event, place))
}

/// 读写在哪：当前位置、末尾、给的位置
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Current,
    End,
    At(u64),
}

/// `NtLockFile` 的参数（文档「NtLockFile」的 10 个）：地址都是程序给的原值，没有检查过；没给的是 0
#[derive(Debug, Clone, Copy)]
pub struct Lock {
    pub file: Handle,
    pub event: Handle,
    pub apc: u64,
    pub io_status_block: u64,
    pub byte_offset: u64,
    pub length: u64,
    pub key: u32,
    pub fail_immediately: bool,
    pub exclusive: bool,
}

/// `NtUnlockFile` 的参数（文档「NtUnlockFile」的 5 个）
#[derive(Debug, Clone, Copy)]
pub struct Unlock {
    pub file: Handle,
    pub io_status_block: u64,
    pub byte_offset: u64,
    pub length: u64,
    pub key: u32,
}

/// 锁、解锁一次的结果：`Ok` 里的写进 IO_STATUS_BLOCK（Information 是 0），调用也答它；`Err` 的 IO_STATUS_BLOCK 不动
pub type Locked = Result<Status, Status>;

/// 句柄、权限、三个地址（ADR 0242）：不是文件 C0000024；读写数据的权限都没有 C0000022（NtLockFile/without_data_access，
/// 只读的、只写的都能锁，/read_only_handle_exclusive、/write_only_handle_shared）；碰不了的地址 C0000005。先后没问过，照 NtReadFile
fn lock_target<H: Host>(
    handles: &Handles<Object<H>>,
    memory: &impl Memory,
    file: Handle,
    io_status_block: u64,
    byte_offset: u64,
    length: u64,
    null_io_status_block: bool,
) -> Result<(OpenFile<H>, u64, u64), Status> {
    let Opened { object, access } = handles.get(file)?;
    let Object::File(file) = object else { return Err(Status::OBJECT_TYPE_MISMATCH) };
    if access & (FILE_READ_DATA | FILE_WRITE_DATA) == 0 {
        return Err(Status::ACCESS_DENIED);
    }
    // 锁的时候 IO_STATUS_BLOCK 给 0 的照样锁、不写结果：借来的 Wine 的 kernelbase.dll 的 LockFile、LockFileEx 给的是 0
    // （SQLite 在底座上就是这样调的）。真 Windows 答 C0000005（NtLockFile/null_iosb），它自己的 kernelbase 不给 0，
    // 照它就用不了借来的 kernelbase，这一道有意不对（ADR 0242）。解锁照真 Windows（NtUnlockFile/null_iosb）
    if !(null_io_status_block && io_status_block == 0) && !memory.can_write(io_status_block, 16) {
        return Err(Status::ACCESS_VIOLATION);
    }
    let start = memory.read_i64(byte_offset).ok_or(Status::ACCESS_VIOLATION)? as u64;
    let length = memory.read_i64(length).ok_or(Status::ACCESS_VIOLATION)? as u64;
    Ok((file, start, length))
}

/// `NtLockFile`（ADR 0242，规矩见 [`crate::lock`]）。成功、锁不上都写 IO_STATUS_BLOCK（/exclusive 写 0、/exclusive_other_handle 写 C0000055）。
/// 不「立刻失败」的等到锁上为止（文档「LockFileEx」），每毫秒再试一次；APC 还没做。给了事件的，锁上、锁不上都触发
pub fn lock<H: Host>(handles: &Handles<Object<H>>, memory: &impl Memory, call: Lock) -> Locked {
    if call.apc != 0 {
        return Err(Status::NOT_IMPLEMENTED);
    }
    let (file, start, length) =
        lock_target(handles, memory, call.file, call.io_status_block, call.byte_offset, call.length, true)?;
    let event = match call.event {
        0 => None,
        handle => match handles.get(handle)? {
            Opened { object: Object::Event(event), .. } => Some(event),
            _ => return Err(Status::OBJECT_TYPE_MISMATCH),
        },
    };
    let answer = loop {
        // NUL 什么都收，锁也是（devfile.c 的 null）
        if file.kind() == Kind::Stream(Stream::Null) {
            break Status::SUCCESS;
        }
        match file.storage().lock(start, length, call.key, call.exclusive) {
            Err(Status::LOCK_NOT_GRANTED) if !call.fail_immediately => {
                std::thread::sleep(std::time::Duration::from_millis(1))
            }
            Ok(()) => break Status::SUCCESS,
            Err(Status::LOCK_NOT_GRANTED) => break Status::LOCK_NOT_GRANTED,
            Err(other) => return Err(other),
        }
    };
    if let Some(event) = event {
        event.set();
    }
    Ok(answer)
}

/// `NtFlushBuffersFile`（文档「NtFlushBuffersFile」「FlushFileBuffers」，ADR 0242）：要写或追加的权限，没有答 C0000022
/// （/read_only、/folder，只追加的行，/append_only）；IO_STATUS_BLOCK 碰不了的 C0000005（给 0 的 Server 2022 答这个，2025 答 C000000D）。
/// 成功写 IO_STATUS_BLOCK
pub fn flush<H: Host>(
    handles: &Handles<Object<H>>,
    memory: &impl Memory,
    file: Handle,
    io_status_block: u64,
) -> Locked {
    let Opened { object, access } = handles.get(file)?;
    let Object::File(file) = object else { return Err(Status::OBJECT_TYPE_MISMATCH) };
    if access & (FILE_WRITE_DATA | FILE_APPEND_DATA) == 0 {
        return Err(Status::ACCESS_DENIED);
    }
    if !memory.can_write(io_status_block, 16) {
        return Err(Status::ACCESS_VIOLATION);
    }
    // 控制台的输出没有这回事，输入是把等着的都丢掉（devfile.c 的 conflush；丢在宿主那边）
    match file.kind() {
        Kind::Stream(Stream::Console(crate::console::End::Output)) => return Err(Status::INVALID_HANDLE),
        Kind::Stream(Stream::Null) => return Err(Status::INVALID_DEVICE_REQUEST),
        _ => file.storage().flush()?,
    }
    Ok(Status::SUCCESS)
}

/// `NtUnlockFile`（ADR 0242）。成功写 IO_STATUS_BLOCK（/exclusive 写 0）；没锁过的答 C000007E，也写（/not_locked_iosb）
pub fn unlock<H: Host>(handles: &Handles<Object<H>>, memory: &impl Memory, call: Unlock) -> Locked {
    let (file, start, length) =
        lock_target(handles, memory, call.file, call.io_status_block, call.byte_offset, call.length, false)?;
    if file.kind() == Kind::Stream(Stream::Null) {
        return Ok(Status::SUCCESS);
    }
    match file.storage().unlock(start, length, call.key) {
        Ok(()) => Ok(Status::SUCCESS),
        Err(Status::RANGE_NOT_LOCKED) => Ok(Status::RANGE_NOT_LOCKED),
        Err(other) => Err(other),
    }
}

impl<S: Storage> File<S> {
    fn read(&self, into: u64, len: u32, place: Place) -> Result<u32, Status> {
        let turn = || self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        match (self.kind, place) {
            // 给位置再读和写一样一气呵成；什么都没读到（到了末尾、读 0 个），当前位置不动（NtReadFile/past_end_offset、zero_at_start）
            (Kind::Disk { keeps_position: true }, Place::At(at)) => {
                let _turn = turn();
                let got = self.storage.read_at(into, len, at)?;
                if got != 0 {
                    self.storage.set_position(at + u64::from(got));
                }
                Ok(got)
            }
            (Kind::Disk { .. }, Place::At(at)) => self.storage.read_at(into, len, at),
            // Adapters/device_read_c0000000
            (Kind::Stream(Stream::Network | Stream::Drive { .. }), _) => Err(Status::INVALID_DEVICE_REQUEST),
            // 管道、控制台：没有位置，读的时候可能要等，不占着「一次一个」，免得另一个线程往同一个句柄写也得等
            (Kind::Stream(stream), _) => self.storage.read_stream(stream, into, len),
            _ => {
                let _turn = turn();
                self.storage.read_here(into, len)
            }
        }
    }

    fn write(&self, memory: &impl Memory, data: u64, len: u32, place: Place) -> Result<(), Status> {
        // 有一个字节不能读，就一个字节都不写（NtWriteFile/half_readable）。不能等 Mac 的 write 自己发现：
        // 它会先把能读的那部分写进文件，再报错
        let readable = memory.can_read(data, len as usize);
        let turn = || self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        match (self.kind, place) {
            // Adapters/device_write_c0000000
            (Kind::Stream(Stream::Network | Stream::Drive { .. }), _) => Err(Status::INVALID_DEVICE_REQUEST),
            // 控制台的输入端写不了，0 个字节也不行（conopen.c 的 `write_file_to_input`、`write_nothing_to_input`）
            (Kind::Stream(Stream::Console(crate::console::End::Input)), _) => Err(Status::INVALID_HANDLE),
            // 位置不算数（NtWriteFile/pipe_offset、console_offset）。写 0 个字节也要走一趟：读的一端走了要报出来，
            // 而且排在坏地址前面（NtWriteFile/pipe_broken_zero、pipe_broken_null_buffer）
            (Kind::Stream(stream), _) => {
                let _turn = turn();
                self.storage.write_stream(stream, data, if readable { len } else { 0 })?;
                if readable {
                    Ok(())
                } else {
                    Err(Status::ACCESS_VIOLATION)
                }
            }
            (Kind::Disk { .. }, _) if !readable => Err(Status::INVALID_USER_BUFFER),
            // 写 0 个字节什么都不变，给了位置也一样（NtWriteFile/zero_past_end）
            (Kind::Disk { .. }, _) if len == 0 => Ok(()),
            (Kind::Disk { .. }, Place::Current) => {
                let _turn = turn();
                self.storage.write_here(data, len)
            }
            (Kind::Disk { .. }, Place::End) => {
                let _turn = turn();
                self.storage.append(data, len)
            }
            (Kind::Folder, _) => Err(Status::INVALID_DEVICE_REQUEST),
            (Kind::Disk { keeps_position: false }, Place::At(at)) => self.storage.write_at(data, len, at),
            // 文档：给位置再写是一气呵成的，所以改完当前位置才轮到别人
            (Kind::Disk { keeps_position: true }, Place::At(at)) => {
                let _turn = turn();
                self.storage.write_at(data, len, at)?;
                self.storage.set_position(at + u64::from(len));
                Ok(())
            }
        }
    }
}

/// 文档「FS_INFORMATION_CLASS」：4 是 FileFsDeviceInformation，程序问标准输入输出是哪类设备（GetFileType）用的就是它。
pub const FILE_FS_DEVICE_INFORMATION: u32 = 4;

/// 3 是卷的大小（FileFsSizeInformation，24 个字节），7 是多了调用者能用多少的（FileFsFullSizeInformation，32 个字节）（ADR 0250）
pub const FILE_FS_SIZE_INFORMATION: u32 = 3;
pub const FILE_FS_FULL_SIZE_INFORMATION: u32 = 7;

/// 盘有几种（文档「GetDriveTypeW」）：插在机器上的、网络上的、光盘
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drive {
    Fixed,
    Remote,
    Optical,
}

/// 盘上的卷另外几类（filefacts.c 的 volume_6、8、11、12、14，文档「FILE_FS_CONTROL_INFORMATION」
/// 「FILE_FS_OBJECTID_INFORMATION」「FILE_FS_SECTOR_SIZE_INFORMATION」「FILE_FS_FULL_SIZE_INFORMATION_EX」，[MS-FSCC] 2.5）
fn volume_facts(class: u32, storage: &impl Storage) -> Result<Vec<u8>, Status> {
    let bytes = |numbers: &[u64]| numbers.iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<u8>>();
    let short = |numbers: &[u32]| numbers.iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<u8>>();
    Ok(match class {
        // 没有配额：默认的上限是没有上限
        6 => bytes(&[0, 0, 0, u64::MAX, u64::MAX, 0]),
        // 卷的 16 个字节的编号，由序列号和建卷的时间来，后面 48 个字节是 0
        8 => {
            let id = storage.identity()?;
            bytes(&[id.volume, id.volume_created as u64, 0, 0, 0, 0, 0, 0])
        }
        11 => {
            let c = storage.capacity()?;
            let physical = c.bytes_per_sector * c.sectors_per_unit;
            // 对齐了；自己的盘还没有寻道时间、收 TRIM。网络上的不说
            let flags = if storage.is_remote()? { 0x3 } else { 0xf };
            short(&[c.bytes_per_sector, physical, physical, physical, flags, 0, 0])
        }
        // 一份数据
        12 => short(&[1]),
        _ => {
            let c = storage.capacity()?;
            let mut out =
                bytes(&[c.total, c.actual_free, 0, c.total, c.caller_free, 0, c.total - c.actual_free, 0, 0, 0, 0]);
            out.extend(short(&[c.sectors_per_unit, c.bytes_per_sector]));
            out
        }
    })
}

/// 卷有多大、还剩多少（文档「FILE_FS_FULL_SIZE_INFORMATION」）：前三个按分配单位（簇）数，一个簇几个扇区、一个扇区几个字节。
/// 调用者能用的不比真剩的多，真剩的不比总的多
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capacity {
    pub total: u64,
    pub caller_free: u64,
    pub actual_free: u64,
    pub sectors_per_unit: u32,
    pub bytes_per_sector: u32,
}

/// 摆成第 3 类（总数、能用的、每簇扇区、每扇区字节，24 个字节）或第 7 类（总数、调用者能用的、真剩的、每簇扇区、每扇区字节，32 个字节）
pub fn capacity_answer(class: u32, c: Capacity) -> Answer {
    let units = |at| [(at, u64::from(c.sectors_per_unit), 4), (at + 4, u64::from(c.bytes_per_sector), 4)];
    let (size, mut fields) = if class == FILE_FS_SIZE_INFORMATION {
        (24, vec![(0, c.total, 8), (8, c.caller_free, 8)])
    } else {
        (32, vec![(0, c.total, 8), (8, c.caller_free, 8), (16, c.actual_free, 8)])
    };
    fields.extend(units(size - 8));
    Answer { size, fields, need_when_wrong: false }
}

/// 卷的第 1 类（FileFsVolumeInformation）：建卷的时间、序列号、卷名长度、支不支持对象号、卷名（ADR 0294）
pub const FILE_FS_VOLUME_INFORMATION: u32 = 1;
/// 卷的第 5 类（FileFsAttributeInformation）：文件系统的属性、一段名字最长多少、文件系统的名字（ADR 0294）
pub const FILE_FS_ATTRIBUTE_INFORMATION: u32 = 5;
/// FILE_FS_DRIVER_PATH_INFORMATION 的名字由调用方传入，另见 [`query_driver_path`]。
pub const FILE_FS_DRIVER_PATH_INFORMATION: u32 = 9;
const DRIVER_PATH_SIZE: u32 = 12;
const VOLUME_CONTROL_SIZE: u32 = 48;
const VOLUME_OBJECT_ID_SIZE: u32 = 64;

/// 答的文件系统：名字照 GitHub 上真 Windows 的答 NTFS，一段名字最长 255（/attribute_20、/attribute_flags）。
/// 属性见 [`FILE_SYSTEM_FLAGS`]
const FILE_SYSTEM_NAME: &str = "NTFS";
pub const LONGEST_NAME_PART: u32 = 255;
/// 文件系统的属性位（文档「GetVolumeInformationW」的 lpFileSystemFlags）：照 GitHub 上 Server 2022 的 NTFS 答
/// （q_stat.h 第二版的 nt_flags；2025 多两位，答 0x3E72EFF）。名字说是 NTFS，属性位就照 NTFS 的；底座没做的功能
/// （压缩、配额、加密这些）程序真去用时照样答「还没做」
pub const FILE_SYSTEM_FLAGS: u32 = 0x03E7_06FF;

/// `NtQueryVolumeInformationFile` 查到的（tools/nt-answers/q_volume.h、q_capacity.h、q_stat.h）：要写的字节和答什么。
/// 答 FileFsDeviceInformation（8 个字节）、卷的容量（第 3 类 24 个、第 7 类 32 个，ADR 0250）、
/// 卷（第 1 类）和文件系统（第 5 类）的名字（ADR 0294）。
/// 先看类别，再看长度，最后看句柄：句柄关了又给了不认识的类别是 C0000003（/closed_bad_class），
/// 句柄关了长度又太短是 C0000004（/closed_short、/cap3_closed_short）。长度够了，多了也只写那么多（/device_disk 的 after、/cap3_long）。
/// 不要权限：只准 SYNCHRONIZE 的句柄也能查（/synchronize_only、/cap3_sync、/volume_sync_only）。
pub fn query_volume<H: Host>(
    handles: &Handles<Object<H>>,
    handle: Handle,
    class: u32,
    length: u64,
) -> Result<(Vec<u8>, Status), Status> {
    query_volume_with_label(handles, handle, class, length, |_| None)
}

/// ADR 0332、q_stat.h 的 volume_folder：卷名和序列号都从同一次打开取。只查第 1 类才问宿主，
/// 句柄表的锁在 get 返回时已放开，查显示名期间关掉再复用这个句柄也不会换成另一份文件。
pub fn query_volume_with_label<H: Host>(
    handles: &Handles<Object<H>>,
    handle: Handle,
    class: u32,
    length: u64,
    label: impl FnOnce(&H::File) -> Option<String>,
) -> Result<(Vec<u8>, Status), Status> {
    let size = match class {
        FILE_FS_DEVICE_INFORMATION => 8,
        FILE_FS_SIZE_INFORMATION => 24,
        FILE_FS_FULL_SIZE_INFORMATION => 32,
        // 文档里两个结构连一个字符的名字、补齐的大小：第 1 类 24（/volume_23 答 C0000004），第 5 类 16（/attribute_12）
        FILE_FS_VOLUME_INFORMATION => 24,
        FILE_FS_ATTRIBUTE_INFORMATION => 16,
        // 两份 fclasses 的 volume_6～15。第 14 类只问到 80，文档 FILE_FS_FULL_SIZE_INFORMATION_EX
        // 有 11 个 64 位计数和两个 ULONG。能认出长度的类也不能拿第 7 类的容量代答。
        6 => u64::from(VOLUME_CONTROL_SIZE),
        8 => u64::from(VOLUME_OBJECT_ID_SIZE),
        FILE_FS_DRIVER_PATH_INFORMATION => u64::from(DRIVER_PATH_SIZE),
        10 | 12 => 4,
        11 => 28,
        13 | 15 => 16,
        14 => 96,
        _ => return Err(Status::INVALID_INFO_CLASS),
    };
    if length < size {
        return Err(Status::INFO_LENGTH_MISMATCH);
    }
    let (file, access) = match handle {
        // 进程的伪句柄不是文件（/current_process）；线程的没问过，照同一个道理
        CURRENT_PROCESS | CURRENT_THREAD => return Err(Status::OBJECT_TYPE_MISMATCH),
        handle => match handles.get(handle)? {
            Opened { object: Object::File(file), access } => (file, access),
            _ => return Err(Status::OBJECT_TYPE_MISMATCH),
        },
    };
    // 文档「NtQueryVolumeInformationFile」：FileFsControlInformation 要能读；filefacts2.c 的 volume_*
    if class == 6 && access & FILE_READ_DATA == 0 {
        return Err(Status::ACCESS_DENIED);
    }
    match file.kind {
        // 控制台见 devfile.c 的 volume
        Kind::Stream(Stream::Null | Stream::Console(_)) if class != FILE_FS_DEVICE_INFORMATION => {
            return Err(Status::INVALID_DEVICE_REQUEST)
        }
        Kind::Stream(Stream::Pipe) if matches!(class, 6 | 8 | 11 | 12 | 14) => return Err(Status::NOT_SUPPORTED),
        _ => {}
    }
    let fixed = |answer: Answer| {
        let mut out = vec![0; answer.size];
        answer.lay_out(&mut out);
        (out, Status::SUCCESS)
    };
    let room = u32::try_from(length).unwrap_or(u32::MAX);
    if file.kind() == Kind::Stream(Stream::Pipe) {
        // 管道自己一个卷：没有时间、卷号、容量（devfile.c 的 volume）
        match class {
            FILE_FS_VOLUME_INFORMATION => {
                let (mut bytes, status) = volume_bytes(&Identity::default(), PIPE_VOLUME, room);
                // 管道没有对象号（devfile.c 的 volume）
                if let Some(objects) = bytes.get_mut(16) {
                    *objects = 0;
                }
                return Ok((bytes, status));
            }
            FILE_FS_ATTRIBUTE_INFORMATION => return Ok(system_bytes(PIPE_SYSTEM, PIPE_FLAGS, u32::MAX, room)),
            FILE_FS_SIZE_INFORMATION => {
                let mut out = vec![0; 24];
                out[16] = 1;
                out[20] = 1;
                return Ok((out, Status::SUCCESS));
            }
            FILE_FS_FULL_SIZE_INFORMATION => return Ok((vec![0; 32], Status::SUCCESS)),
            _ => {}
        }
    }
    Ok(match class {
        FILE_FS_DEVICE_INFORMATION => {
            let (device, characteristics) = match file.kind.device() {
                // 真 Windows 盘的根也是 7（文档「Specifying Device Types」的 FILE_DEVICE_DISK）。借来的 kernelbase 的 GetDriveTypeW
                // 只问盘的根，只把 8（FILE_DEVICE_DISK_FILE_SYSTEM）当成固定的盘，照 7 答程序就看到「不知道是什么盘」；
                // 为了程序看到的和真 Windows 一样（Window/drives_mask 的 type=3），盘的根答 8。光盘同理：它认 3
                // （FILE_DEVICE_CD_ROM_FILE_SYSTEM）；网络上的多一个特性 0x10（[MS-FSCC] 2.5.10 的 FILE_REMOTE_DEVICE）
                (0x7, characteristics) => match file.storage().drive_root() {
                    None => (0x7, characteristics),
                    Some(Drive::Fixed) => (0x8, characteristics),
                    Some(Drive::Remote) => (0x8, characteristics | 0x10),
                    Some(Drive::Optical) => (0x3, characteristics),
                },
                device => device,
            };
            fixed(Answer {
                size: 8,
                fields: vec![(0, device.into(), 4), (4, characteristics.into(), 4)],
                need_when_wrong: false,
            })
        }
        FILE_FS_VOLUME_INFORMATION => {
            let id = file.storage().identity()?;
            volume_bytes(&id, &label(file.storage()).unwrap_or_default(), room)
        }
        FILE_FS_ATTRIBUTE_INFORMATION => file_system_bytes(room),
        FILE_FS_SIZE_INFORMATION | FILE_FS_FULL_SIZE_INFORMATION => {
            fixed(capacity_answer(class, file.storage().capacity()?))
        }
        6 | 8 | 11 | 12 | 14 if file.is_on_disk() => (volume_facts(class, file.storage())?, Status::SUCCESS),
        // fclasses.c 用普通目录、volume.c 用普通文件查这三类，长度够了也答 C000000D，Information 不动。
        10 | 13 | 15 if file.is_on_disk() => return Err(Status::INVALID_PARAMETER),
        _ => return Err(Status::NOT_IMPLEMENTED),
    })
}

/// 文档 FILE_FS_DRIVER_PATH_INFORMATION 的 DriverNameLength 在第 4 字节。
/// 两份 fclasses 的 volume_9 给目录句柄和空名。还没做查指定驱动是否在路径上。
pub fn query_driver_path<H: Host>(handles: &Handles<Object<H>>, memory: &impl Memory, call: FileInformation) -> Status {
    let file = match information_file(
        handles,
        memory,
        call,
        |_| Some(DRIVER_PATH_SIZE),
        |at, len| memory.can_write(at, len as usize),
    ) {
        Ok((file, _)) => file,
        Err(status) => return status,
    };
    let mut header = [0; 8];
    if !memory.read(call.buffer, &mut header) {
        return Status::ACCESS_VIOLATION;
    }
    if file.is_on_disk() && header[4..] == [0; 4] {
        Status::OBJECT_NAME_INVALID
    } else {
        Status::NOT_IMPLEMENTED
    }
}

/// NtSetVolumeInformationFile。两份 fclasses 的 set_volume_0～16：只有四类接受检查。
/// 普通文件设卷标和卷标志被拒绝，不改 Mac 的卷。第 6、8 类只问到 40 字节，
/// 长度按文档 FILE_FS_CONTROL_INFORMATION、FILE_FS_OBJECTID_INFORMATION，够长后留待真机。
pub fn set_volume<H: Host>(handles: &Handles<Object<H>>, memory: &impl Memory, call: FileInformation) -> Status {
    let need = match call.class {
        2 => 8,
        6 => VOLUME_CONTROL_SIZE,
        8 => VOLUME_OBJECT_ID_SIZE,
        10 => 4,
        _ => return Status::INVALID_INFO_CLASS,
    };
    match information_file(handles, memory, call, |_| Some(need), |at, len| memory.can_read(at, len as usize)) {
        Err(status) => status,
        Ok((file, _)) if file.is_disk() && matches!(call.class, 2 | 10) => Status::ACCESS_DENIED,
        Ok(_) => Status::NOT_IMPLEMENTED,
    }
}

/// 卷的第 1 类：建卷的时间 8、序列号 4（64 位序列号的低 32 位）、卷名的字节数 4、支不支持对象号 1（NTFS 是 1）、补 1、卷名。
/// 卷名放不下的写到放得下为止，卷名长度照全的写，答 80000005；Information 是写了多少（/volume_24、/volume_128）
pub fn volume_bytes(id: &Identity, label: &str, room: u32) -> (Vec<u8>, Status) {
    let wide: Vec<u8> = label.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = Vec::with_capacity(18 + wide.len());
    out.extend_from_slice(&id.volume_created.to_le_bytes());
    out.extend_from_slice(&(id.volume as u32).to_le_bytes());
    out.extend_from_slice(&(wide.len() as u32).to_le_bytes());
    out.extend_from_slice(&[1, 0]);
    out.extend_from_slice(&wide);
    if out.len() > room as usize {
        // fclasses 的 volume_1（两种位数）：25、27、29、31 字节也用满，不像文件名那样取偶数。
        out.truncate(room as usize);
        (out, Status::BUFFER_OVERFLOW)
    } else {
        (out, Status::SUCCESS)
    }
}

/// 卷的第 5 类：属性 4、一段名字最长多少 4、名字的字节数 4、名字。和第 1 类不同，名字放不下时名字长度写的是
/// 写进去了多少（/attribute_16 答 80000005、name_len=4、只写了「NT」）
pub fn file_system_bytes(room: u32) -> (Vec<u8>, Status) {
    system_bytes(FILE_SYSTEM_NAME, FILE_SYSTEM_FLAGS, LONGEST_NAME_PART, room)
}

/// 管道那个卷的名字、文件系统、标志（文档「GetVolumeInformation」的 FILE_CASE_PRESERVED_NAMES），devfile.c 的 volume
const PIPE_VOLUME: &str = "NamedPipe";
const PIPE_SYSTEM: &str = "NPFS";
const PIPE_FLAGS: u32 = 2;

fn system_bytes(name: &str, flags: u32, longest: u32, room: u32) -> (Vec<u8>, Status) {
    let wide: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    // 两份 fclasses 的 volume_5：给 17、19 字节，Information 分别是 0x11、0x13。
    let fits = wide.len().min((room as usize).saturating_sub(12));
    let mut out = Vec::with_capacity(12 + fits);
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&longest.to_le_bytes());
    out.extend_from_slice(&(fits as u32).to_le_bytes());
    out.extend_from_slice(&wide[..fits]);
    (out, if fits < wide.len() { Status::BUFFER_OVERFLOW } else { Status::SUCCESS })
}

/// 查、设文件信息的「查什么、设什么」（文档「FILE_INFORMATION_CLASS enumeration (wdm.h)」）：14 是当前位置；
/// 文档里最后一个是 FileMaximumInformation（84），它和比它大的、还有 0 都不是能查的（/class_zero、/bad_class）。
pub const FILE_POSITION_INFORMATION: u32 = 14;
/// 5 是标准信息（FileStandardInformation），只能查
pub const FILE_STANDARD_INFORMATION: u32 = 5;
/// 4 是基本信息（FileBasicInformation）
pub const FILE_BASIC_INFORMATION: u32 = 4;
/// 9 是名字（FileNameInformation，ADR 0254）：不带盘符、从 `\` 起的路径，只能查
pub const FILE_NAME_INFORMATION: u32 = 9;
/// [MS-FSCC] FileNormalizedNameInformation：规范路径也用 FILE_NAME_INFORMATION 返回。
pub const FILE_NORMALIZED_NAME_INFORMATION: u32 = 48;
/// 按句柄查的其余几类（ADR 0294，文档「FILE_INFORMATION_CLASS enumeration (wdm.h)」和各类的结构）：
/// 内部号 6、扩展属性大小 7、权限 8、打开方式 16、对齐 17、全部 18、网络打开 34、属性标签 35、文件号 59、stat 68、分不分大小写 71
pub const FILE_INTERNAL_INFORMATION: u32 = 6;
pub const FILE_EA_INFORMATION: u32 = 7;
pub const FILE_ACCESS_INFORMATION: u32 = 8;
pub const FILE_MODE_INFORMATION: u32 = 16;
pub const FILE_ALIGNMENT_INFORMATION: u32 = 17;
pub const FILE_ALL_INFORMATION: u32 = 18;
pub const FILE_NETWORK_OPEN_INFORMATION: u32 = 34;
pub const FILE_ATTRIBUTE_TAG_INFORMATION: u32 = 35;
const FILE_COMPRESSION_INFORMATION: u32 = 28;
/// 读写的优先级，文档「FILE_IO_PRIORITY_HINT_INFORMATION」
const FILE_IO_PRIORITY_HINT_INFORMATION: u32 = 43;
/// 文档「IO_PRIORITY_HINT」的 IoPriorityNormal
const NORMAL_HINT: u8 = 2;
pub const FILE_IS_REMOTE_DEVICE_INFORMATION: u32 = 51;
pub const FILE_STANDARD_LINK_INFORMATION: u32 = 54;
pub const FILE_ID_INFORMATION: u32 = 59;
pub const FILE_STAT_INFORMATION: u32 = 68;
pub const FILE_CASE_SENSITIVE_INFORMATION: u32 = 71;

/// 全部信息（第 18 类）里名字从哪起：前面是基本 40、标准 24、内部号 8、扩展属性 4、权限 4、位置 8、打开方式 4、对齐 4
pub const ALL_NAME_AT: usize = 96;
/// 第 18 类至少要这么长（文档里的结构连一个字符的名字、补齐一共 104，/all_100 答 C0000004、/all_104 答 80000005）
const ALL_SIZE: u32 = 104;

/// 文件号和卷（ADR 0294）。`volume` 是 64 位的卷序列号：第 59 类答整个，卷的第 1 类答低 32 位（/id_file 的 serial_volume）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Identity {
    pub file: u64,
    pub volume: u64,
    /// 卷是什么时候建的（卷的第 1 类，FILETIME），不是 0（/volume_128 的 creation_set）
    pub volume_created: i64,
}

/// stat（第 68 类）答的权限：GitHub 上真 Windows 的文件、文件夹、只读的文件、只准读属性的句柄都答 0x1F01FF（/stat_file 这些），
/// 是调用者对这个文件能有的权限，不看句柄
const EFFECTIVE_ACCESS: u32 = FILE_ALL_ACCESS;

/// 10 是改名（FileRenameInformation），只能设
pub const FILE_RENAME_INFORMATION: u32 = 10;
/// 65 是改名带 Flags（FileRenameInformationEx，文档「FILE_RENAME_INFORMATION」：Windows 10 1709 起）。Rust、Go 的标准库、git 先用它
pub const FILE_RENAME_INFORMATION_EX: u32 = 65;
/// 11 是建硬链接（FileLinkInformation，ADR 0254）：和改名一样的结构（文档「FILE_LINK_INFORMATION」），只能设
pub const FILE_LINK_INFORMATION: u32 = 11;
/// 72 是建硬链接带 Flags（FileLinkInformationEx，文档「FILE_LINK_INFORMATION」：Windows 10 1809 起，ADR 0256）
pub const FILE_LINK_INFORMATION_EX: u32 = 72;
/// 20 是文件尾（FileEndOfFileInformation），19 是分配量（FileAllocationInformation），都只能设（ADR 0243）
pub const FILE_END_OF_FILE_INFORMATION: u32 = 20;
pub const FILE_ALLOCATION_INFORMATION: u32 = 19;
/// 13 是设成关掉时删除（FileDispositionInformation，一个字节的 DeleteFile），64 是带标志的（FileDispositionInformationEx，
/// 4 个字节的 Flags），都只能设（ADR 0249）
pub const FILE_DISPOSITION_INFORMATION: u32 = 13;
pub const FILE_DISPOSITION_INFORMATION_EX: u32 = 64;
/// 文件最大多大：文档「NTFS overview」簇是 4 KB 时最大 16 TB；1 PiB、0x7fff_ffff_ffff_ffff 真 Windows 都答 C000000D
/// （/eof_huge、/eof_max）。Mac 的盘（APFS）能建稀疏的大文件，Wine 照建（1 PiB 答 0），这里照真 Windows
const LARGEST_FILE: u64 = 1 << 44;
const FILE_MAXIMUM_INFORMATION: u32 = 84;

/// `NtQueryInformationFile`、`NtSetInformationFile` 的参数（两个调用一样）
#[derive(Debug, Clone, Copy)]
pub struct FileInformation {
    pub file: Handle,
    pub io_status_block: u64,
    pub buffer: u64,
    pub length: u32,
    pub class: u32,
}

/// 两个调用共同的先后（真 Windows 的答案，q_position.h，ADR 0177），每一步都在句柄之前：
/// 查什么不对 C0000003（句柄不对、长度不够时也先说它）→ 长度不够 C0000004（句柄不对时也先说它）→
/// 放结果（拿值）、IO_STATUS_BLOCK 的地方不能用 C0000005 → 句柄不对 C0000008、不是文件 C0000024。
/// `size` 是这个调用做了的类要多少字节，没做的类答「还没做」（C0000002）。
/// 真机 q_stat.h 的 access_duplicated、all_fields：权限属于这次打开。号码可以在别的线程
/// 关掉后立即复用，所以从同一份句柄记录取文件和权限，后面只用这份，不再按号码查。
pub(crate) fn information_file<H: Host>(
    handles: &Handles<Object<H>>,
    memory: &impl Memory,
    call: FileInformation,
    size: impl Fn(u32) -> Option<u32>,
    buffer_ok: impl Fn(u64, u32) -> bool,
) -> Result<(OpenFile<H>, u32), Status> {
    if call.class == 0 || call.class >= FILE_MAXIMUM_INFORMATION {
        return Err(Status::INVALID_INFO_CLASS);
    }
    let need = size(call.class).ok_or(Status::NOT_IMPLEMENTED)?;
    if call.length < need {
        return Err(Status::INFO_LENGTH_MISMATCH);
    }
    // IO_STATUS_BLOCK 在 64 位程序里是两个 8 字节
    if !buffer_ok(call.buffer, need) || !memory.can_write(call.io_status_block, 16) {
        return Err(Status::ACCESS_VIOLATION);
    }
    if matches!(call.file, CURRENT_PROCESS | CURRENT_THREAD) {
        return Err(Status::OBJECT_TYPE_MISMATCH);
    }
    let opened = handles.get(call.file)?;
    match opened.object {
        Object::File(file) => Ok((file, opened.access)),
        // 事件（/position_event）
        _ => Err(Status::OBJECT_TYPE_MISMATCH),
    }
}

/// `NtQueryInformationFile` 查到的：要写的字节（Information 就是它的长度）。
/// 当前位置：Information 是 8，只写 8 个字节，给的地方再大也是（/position_long）。不看权限，只有读属性的也行
/// （/position_attributes_only）；异步打开的、管道也答，读写不动它（/position_async、/position_pipe）。
/// 标准信息：24 个字节都写（/standard_file、/standard_dir）。
/// 其余几类（ADR 0294，tools/nt-answers/q_stat.h）：长度少了 C0000004、什么都不写，多了也只写那么多（/*_short、/*_long）。
/// 要读属性权限的是基本、网络打开、属性标签、stat、全部（没有答 C0000022，/*_sync_only、/*_read_data_only）；
/// 内部号、扩展属性大小、权限、打开方式、对齐、文件号只准同步的句柄也能查。
/// 第 18 类这里只给前 96 个字节，外面拿一起返回的同一个文件查名字，再用 [`all_bytes`] 接上。
pub fn query<H: Host>(
    handles: &Handles<Object<H>>,
    memory: &impl Memory,
    call: FileInformation,
) -> Result<(OpenFile<H>, Vec<u8>), Status> {
    let need = query_size(call.class, crate::wow::is_on())?;
    let (file, access) =
        information_file(handles, memory, call, |_| Some(need), |at, len| memory.can_write(at, len as usize))?;
    if needs_read_attributes(call.class) && access & FILE_READ_ATTRIBUTES == 0 {
        return Err(Status::ACCESS_DENIED);
    }
    // 只能写的管道问不了优先级（filefacts2.c 的 more_write）；第 44 类也要能读（infoaccess.c）
    if matches!(call.class, FILE_IO_PRIORITY_HINT_INFORMATION | 44) && access & FILE_READ_DATA == 0 {
        return Err(Status::ACCESS_DENIED);
    }
    if call.class == FILE_POSITION_INFORMATION && file.keeps_stream_position() && !file.storage().is_pipe_device() {
        let at = file.at.load(Relaxed).to_le_bytes().to_vec();
        return Ok((file, at));
    }
    check_device_class(file.kind(), file.storage().is_pipe_device(), call.class)?;
    let refused = match call.class {
        25 | 26 | 29 | 32 | 33 | 45 | 49 | 55 | 62 | 75 => Some(Status::INVALID_PARAMETER),
        44 if file.is_folder() => Some(Status::INVALID_PARAMETER),
        44 => Some(Status::INVALID_DEVICE_REQUEST),
        _ => None,
    };
    if file.is_on_disk() {
        if let Some(status) = refused {
            return Err(query_error(memory, call, status));
        }
    }
    // [MS-FSCC] FileStreamInformation：文件夹只有附加的（Ads/on_folder_read）。放不下的只给整条的，
    // fclasses.c 的 query_22：32～37 字节一条都放不下，Information 是 0。
    if file.is_on_disk() && call.class == FILE_STREAM_INFORMATION {
        let (out, whole) = crate::stream::list(&file.storage().streams()?, call.length as usize);
        if !memory.can_write(call.buffer, out.len()) {
            return Err(Status::ACCESS_VIOLATION);
        }
        if !whole {
            return Err(query_error(memory, call, Status::BUFFER_OVERFLOW));
        }
        return Ok((file, out));
    }
    let bytes = answer(&file, call.class, access)?;
    Ok((file, bytes))
}

/// piperoot.c 的 device_class_*、null_device_class_*。先过长度、句柄和权限，
/// 第 8、16 类仍能问权限和打开方式。管道不写 IO_STATUS_BLOCK（fclasses.c 的 query_pipe）。
fn check_device_class(kind: Kind, device: bool, class: u32) -> Result<(), Status> {
    let common = matches!(
        class,
        FILE_BASIC_INFORMATION | FILE_INTERNAL_INFORMATION | FILE_POSITION_INFORMATION | FILE_ALL_INFORMATION
    );
    // filefacts2.c 的 more_*
    let disk_only = matches!(
        class,
        FILE_NETWORK_OPEN_INFORMATION
            | FILE_ATTRIBUTE_TAG_INFORMATION
            | FILE_STANDARD_LINK_INFORMATION
            | FILE_ID_INFORMATION
            | FILE_STAT_INFORMATION
            | FILE_CASE_SENSITIVE_INFORMATION
    );
    match kind {
        Kind::Stream(Stream::Null)
            if common || disk_only || class == FILE_EA_INFORMATION || matches!(class, 22 | 28 | 48) =>
        {
            Err(Status::INVALID_INFO_CLASS)
        }
        Kind::Stream(Stream::Pipe) if device && (common || class == FILE_STANDARD_INFORMATION) => {
            Err(Status::INVALID_PARAMETER)
        }
        Kind::Stream(Stream::Pipe) if disk_only || matches!(class, 21 | 22 | 25 | 26 | 28 | 32 | 33) => {
            Err(Status::INVALID_PARAMETER)
        }
        _ => Ok(()),
    }
}

/// 文档「File Streams」的默认流名。全是 ASCII，UTF-16 的单元数就是字节串的长度。
pub const DEFAULT_STREAM: &str = "::$DATA";
const FILE_STREAM_INFORMATION: u32 = 22;

fn query_error(memory: &impl Memory, call: FileInformation, status: Status) -> Status {
    let mut block = [0; 16];
    block[..4].copy_from_slice(&status.0.to_le_bytes());
    memory.write(call.io_status_block, &block);
    status
}

/// fclasses.windows-2025.txt 和 small32 同卷的 query、bad_handle：不能查的类先于长度、句柄。
/// WOW64 拒绝时是 C0000002，第 75 类也不让查。第 83 类没问过。9、23、24、48 在宿主另有入口。
fn query_size(class: u32, wow: bool) -> Result<u32, Status> {
    Ok(match class {
        75 if wow => return Err(Status::NOT_IMPLEMENTED),
        47 if wow => 8,
        FILE_POSITION_INFORMATION => 8,
        FILE_STANDARD_INFORMATION => 24,
        FILE_BASIC_INFORMATION => 40,
        FILE_INTERNAL_INFORMATION => 8,
        FILE_EA_INFORMATION | FILE_ACCESS_INFORMATION | FILE_MODE_INFORMATION | FILE_ALIGNMENT_INFORMATION => 4,
        FILE_CASE_SENSITIVE_INFORMATION => 4,
        FILE_NETWORK_OPEN_INFORMATION => 56,
        FILE_ATTRIBUTE_TAG_INFORMATION => 8,
        FILE_ID_INFORMATION => 24,
        FILE_STAT_INFORMATION => 72,
        FILE_ALL_INFORMATION => ALL_SIZE,
        // fclasses.c 的 query、bad_handle。先认出合法长度，内容还不清楚的仍由 answer 答没做。
        FILE_IS_REMOTE_DEVICE_INFORMATION => 1,
        53 => 2,
        41 | 43 | 74..=76 => 4,
        21 | 49 | 58 | 67 => 8,
        45 | FILE_STANDARD_LINK_INFORMATION => 12,
        25 | 28 | 33 | 47 | 82 => 16,
        44 => 20,
        26 => 24,
        FILE_STREAM_INFORMATION | 46 => 32,
        62 => 36,
        32 => 56,
        29 => 72,
        70 => 96,
        77 => 104,
        55 => 116,
        83 => return Err(Status::NOT_IMPLEMENTED),
        0..=82 if wow => return Err(Status::NOT_IMPLEMENTED),
        _ => return Err(Status::INVALID_INFO_CLASS),
    })
}

/// 基本信息要读属性的权限（/basic_without_read_attributes），当前位置不要（/position_attributes_only）；
/// 网络打开、属性标签、stat、全部也要（/network_sync_only、/tag_read_data_only、/stat_sync_only、/all_sync_only），
/// 其余几类见 infoaccess.c：每一类各拿七种权限问过
fn needs_read_attributes(class: u32) -> bool {
    matches!(
        class,
        FILE_BASIC_INFORMATION
            | FILE_NETWORK_OPEN_INFORMATION
            | FILE_ATTRIBUTE_TAG_INFORMATION
            | FILE_STAT_INFORMATION
            | FILE_ALL_INFORMATION
            | FILE_IS_REMOTE_DEVICE_INFORMATION
            | crate::completion::FILE_IO_COMPLETION_NOTIFICATION_INFORMATION
            | FILE_CASE_SENSITIVE_INFORMATION
            | 25
            | 45
    )
}

/// 一类的答案。`access` 是这个句柄的权限（第 8 类答它，/access_values、/access_duplicated）
fn answer<S: Storage>(file: &File<S>, class: u32, access: u32) -> Result<Vec<u8>, Status> {
    let storage = file.storage();
    let mut out = Vec::new();
    let mut put = |bytes: &[u8]| out.extend_from_slice(bytes);
    match class {
        // 问数据段时借用了当前位置（[`Storage::allocated`]），等它放回来。管道的写可能占着很久，它没有位置，不等
        FILE_POSITION_INFORMATION if file.is_disk() => put(&file.in_turn(Storage::position).to_le_bytes()),
        FILE_POSITION_INFORMATION => put(&storage.position().to_le_bytes()),
        FILE_BASIC_INFORMATION => put(&storage.basic()?),
        // piperoot.c 的 null_device_class_5
        FILE_STANDARD_INFORMATION if file.kind() == Kind::Stream(Stream::Null) => {
            put(&Standard { allocation: 0, end_of_file: 0, links: 1, delete_pending: false, directory: false }.bytes());
        }
        FILE_STANDARD_INFORMATION => put(&storage.standard()?.bytes()),
        // 微软 FILE_INFORMATION_CLASS 的 FileIsRemoteDeviceInformation，两份 fclasses 的 query_51：
        // 是否远程只写一个字节
        FILE_IS_REMOTE_DEVICE_INFORMATION if file.is_on_disk() => put(&[u8::from(storage.is_remote()?)]),
        // 文档「FILE_COMPRESSION_INFO」：真占多少、格式、三个移位数（compressioninfo.c）。文件夹没问过
        FILE_COMPRESSION_INFORMATION if file.is_disk() => {
            put(&file.in_turn(Storage::compressed_size)?.to_le_bytes());
            put(&[0; 8]);
        }
        // 管道、NUL 不是远程的（filefacts2.c 的 more_*）
        FILE_IS_REMOTE_DEVICE_INFORMATION if matches!(file.kind(), Kind::Stream(Stream::Pipe | Stream::Null)) => {
            put(&[0])
        }
        // 微软 FILE_STANDARD_LINK_INFORMATION、两份 fclasses 的 query_54。两个 ULONG 后是
        // DeletePending、Directory，补到 12 字节。只准同步、只准读内容的句柄也答（LinkCount/sync、data）
        FILE_STANDARD_LINK_INFORMATION => {
            let (standard, total) = storage.standard_link()?;
            put(&standard.links.to_le_bytes());
            put(&total.to_le_bytes());
            put(&[standard.delete_pending.into(), standard.directory.into(), 0, 0]);
        }
        FILE_INTERNAL_INFORMATION => put(&storage.internal_number()?.to_le_bytes()),
        // 没有扩展属性（/ea_file、/ea_folder）
        FILE_EA_INFORMATION => put(&0u32.to_le_bytes()),
        FILE_ACCESS_INFORMATION => put(&access.to_le_bytes()),
        FILE_MODE_INFORMATION => put(&file.mode().to_le_bytes()),
        // FILE_IO_COMPLETION_NOTIFICATION_INFORMATION，fclasses.c 的 query_41：4 字节 Flags。
        crate::completion::FILE_IO_COMPLETION_NOTIFICATION_INFORMATION => put(&file.completion().flags().to_le_bytes()),
        // 文件、文件夹、不经缓存打开的都答 1（/alignment_values，FILE_WORD_ALIGNMENT）
        // 管道、NUL 答 0（filefacts2.c 的 more_*）
        FILE_ALIGNMENT_INFORMATION => {
            let alignment: u32 = match file.kind() {
                Kind::Stream(Stream::Pipe | Stream::Null) => 0,
                // 盘、卷是 FILE_LONG_ALIGNMENT（diskdev.c 的 file）
                Kind::Stream(Stream::Drive { .. }) => 3,
                _ => 1,
            };
            put(&alignment.to_le_bytes());
        }
        // 读写的优先级（文档「FILE_IO_PRIORITY_HINT_INFORMATION」，filefacts.c 的 hint_*）：没设过是平常
        FILE_IO_PRIORITY_HINT_INFORMATION => put(&u32::from(file.hint.load(Relaxed)).to_le_bytes()),
        // 不分大小写（Mac 的盘默认就不分；/case_folder 答 0）
        FILE_CASE_SENSITIVE_INFORMATION => put(&0u32.to_le_bytes()),
        // 4 个时间、分配量、文件尾、属性，补 4 个字节的 0；和按名字查的全部属性一样（/network_file 的 same_as_full）
        FILE_NETWORK_OPEN_INFORMATION => {
            let (basic, standard) = (storage.basic()?, storage.standard()?);
            put(&basic[..32]);
            put(&standard.allocation.to_le_bytes());
            put(&standard.end_of_file.to_le_bytes());
            put(&basic[32..36]);
            put(&[0; 4]);
        }
        // 属性，再是重解析标签（盘上的普通文件、文件夹是 0，/tag_file、/tag_folder；链接自己是 [`IO_REPARSE_TAG_SYMLINK`]）
        FILE_ATTRIBUTE_TAG_INFORMATION => {
            let basic = storage.basic()?;
            put(&basic[32..36]);
            put(&tag_of(&basic, storage.is_junction()).to_le_bytes());
        }
        // 64 位的卷序列号，再是 16 个字节的文件号：低 8 个字节是内部号、高 8 个是 0（/id_file）
        FILE_ID_INFORMATION => {
            let id = storage.identity()?;
            put(&id.volume.to_le_bytes());
            put(&id.file.to_le_bytes());
            put(&0u64.to_le_bytes());
        }
        // 文件号、4 个时间、分配量、文件尾、属性、重解析标签、链接数、权限；分配量、文件尾和第 5 类一样，
        // 文件夹也是（/stat_folder 的 alloc_standard、eof_standard）
        FILE_STAT_INFORMATION => {
            let (id, basic, standard) = (storage.identity()?, storage.basic()?, storage.standard()?);
            put(&id.file.to_le_bytes());
            put(&basic[..32]);
            put(&standard.allocation.to_le_bytes());
            put(&standard.end_of_file.to_le_bytes());
            put(&basic[32..36]);
            put(&tag_of(&basic, storage.is_junction()).to_le_bytes());
            put(&standard.links.to_le_bytes());
            put(&EFFECTIVE_ACCESS.to_le_bytes());
        }
        // 前 96 个字节：基本、标准、内部号、扩展属性、权限、位置、打开方式、对齐，各和单查的一样（/all_fields）
        FILE_ALL_INFORMATION => {
            for part in [
                FILE_BASIC_INFORMATION,
                FILE_STANDARD_INFORMATION,
                FILE_INTERNAL_INFORMATION,
                FILE_EA_INFORMATION,
                FILE_ACCESS_INFORMATION,
                FILE_POSITION_INFORMATION,
                FILE_MODE_INFORMATION,
                FILE_ALIGNMENT_INFORMATION,
            ] {
                put(&answer(file, part, access)?);
            }
        }
        _ => return Err(Status::NOT_IMPLEMENTED),
    }
    Ok(out)
}

/// 基本信息的 40 个字节里那个属性对的重解析标记
fn tag_of(basic: &[u8; 40], junction: bool) -> u32 {
    reparse_tag(u32::from_le_bytes([basic[32], basic[33], basic[34], basic[35]]), junction)
}

/// 第 18 类：前 96 个字节（[`query`]）接上名字（第 9 类的样子，[`name_bytes`]），给的地方有 `room` 个字节。
/// 放不下的写到放得下为止，名字长度照全的写，Information 是写了多少，答 80000005（/all_104、/all_one_short）
pub fn all_bytes(fixed: Vec<u8>, name: &str, room: u32) -> (Vec<u8>, Status) {
    let (named, status) = name_bytes(name, room.saturating_sub(ALL_NAME_AT as u32));
    let mut out = fixed;
    out.extend_from_slice(&named);
    (out, status)
}

/// ADR 0254、两种位数 fclasses.c 的 query_9、query_48、bad_handle_48：两类都至少 8 个字节，
/// 不够的先于坏句柄拒绝。名字在外面找。
pub fn name_query<H: Host>(
    handles: &Handles<Object<H>>,
    memory: &impl Memory,
    call: FileInformation,
) -> Result<OpenFile<H>, Status> {
    let size = |class| matches!(class, FILE_NAME_INFORMATION | FILE_NORMALIZED_NAME_INFORMATION).then_some(8);
    information_file(handles, memory, call, size, |at, len| memory.can_write(at, len as usize)).map(|(file, _)| file)
}

/// 第 9、48 类的答案：4 个字节的名字长度（字节数），再是名字（UTF-16，不带结尾的 0），给的地方有 `room` 个字节。
/// 放不下时写放得下的整个字（给 11 个字节写 10 个，/name_room_11）、长度照全的写，答 80000005
pub fn name_bytes(name: &str, room: u32) -> (Vec<u8>, Status) {
    pipe_name_bytes(name, room & !1)
}

/// 命名管道的第 9 类：同 [`name_bytes`]，只是放不下时单数个字节也写满（给 9 个写 9 个，Pipe/name_room_9）
pub fn pipe_name_bytes(name: &str, room: u32) -> (Vec<u8>, Status) {
    let wide: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = (wide.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(&wide);
    if out.len() > room as usize {
        out.truncate(room as usize);
        (out, Status::BUFFER_OVERFLOW)
    } else {
        (out, Status::SUCCESS)
    }
}

/// fclasses.c 的 set_0 到 set_82：留给没实现的设置。只查过不能设的类直接拒绝；
/// 能设的先查长度和句柄，不能因为还没做就让调用者误以为设好了。
pub fn other_setting<H: Host>(
    handles: &Handles<Object<H>>,
    memory: &impl Memory,
    call: FileInformation,
) -> Result<(), Status> {
    let need = match call.class {
        16 | 43 | 71 | 74..=76 => 4,
        27 | 39 | 40 | 67 => 8,
        25 | 36 | 42 | 61 | 69 => 16,
        44 => 20,
        31 => 24,
        // 文档 FILE_OBJECTID_INFORMATION、FILE_QUOTA_INFORMATION，set_29、32 到 48 都嫌短。
        29 => 72,
        32 => 56,
        83 => return Err(Status::NOT_IMPLEMENTED),
        _ => return Err(Status::INVALID_INFO_CLASS),
    };
    let (file, _) =
        information_file(handles, memory, call, |_| Some(need), |at, len| memory.can_read(at, len as usize))?;
    // 读写的优先级：很低、低、平常可以设，更高的给不了（filefacts.c 的 hint_*）。只读的句柄、管道、NUL、文件夹都行
    if call.class == FILE_IO_PRIORITY_HINT_INFORMATION {
        let mut wanted = [0; 4];
        if !memory.read(call.buffer, &mut wanted) {
            return Err(Status::ACCESS_VIOLATION);
        }
        let hint = u8::try_from(u32::from_le_bytes(wanted)).ok().filter(|hint| *hint <= NORMAL_HINT);
        file.hint.store(hint.ok_or(Status::INVALID_PARAMETER)?, Relaxed);
        return Ok(());
    }
    if !file.is_disk() {
        return Err(Status::NOT_IMPLEMENTED);
    }
    match call.class {
        // FileValidDataLengthInformation、FileIoStatusBlockRangeInformation 要特权（set_39、42），不改文件。
        39 | 42 => Err(Status::PRIVILEGE_NOT_HELD),
        // 普通文件不能设邮槽的等待时间，也不能把普通文件设成区分大小写的目录。
        25 | 71 => Err(Status::INVALID_PARAMETER),
        // 同步句柄不能取消两种同步方式（FILE_MODE_INFORMATION，set_16 给的是 0）。
        16 if file.mode() & (FILE_SYNCHRONOUS_IO_ALERT | FILE_SYNCHRONOUS_IO_NONALERT) != 0 => {
            let mut bytes = [0; 4];
            if !memory.read(call.buffer, &mut bytes) {
                return Err(Status::ACCESS_VIOLATION);
            }
            if u32::from_le_bytes(bytes) & (FILE_SYNCHRONOUS_IO_ALERT | FILE_SYNCHRONOUS_IO_NONALERT) == 0 {
                return Err(Status::INVALID_PARAMETER);
            }
            Err(Status::NOT_IMPLEMENTED)
        }
        _ => Err(Status::NOT_IMPLEMENTED),
    }
}

/// `NtSetInformationFile` 设当前位置：成功时 Information 是 0。末尾以后也行，文件不变长（/position_past_end_text），
/// 最大到 0x7fffffffffffffff（/position_huge）；负数 C000000D，位置不动（/position_negative）。权限同上不看。
pub fn set_position<H: Host>(
    handles: &Handles<Object<H>>,
    memory: &impl Memory,
    call: FileInformation,
) -> Result<(), Status> {
    let size = |class| (class == FILE_POSITION_INFORMATION).then_some(8);
    let (file, _) = information_file(handles, memory, call, size, |at, len| memory.can_read(at, len as usize))?;
    let at = memory.read_i64(call.buffer).ok_or(Status::ACCESS_VIOLATION)?;
    let at = u64::try_from(at).map_err(|_| Status::INVALID_PARAMETER)?;
    if file.is_disk() {
        // 不排队的话，正在问数据段的那条线程会把刚设的位置放回去
        file.in_turn(|storage| storage.set_position(at));
    } else if file.keeps_stream_position() {
        file.at.store(at, Relaxed);
    } else {
        // 异步打开的交给设备，都不收（devfile.c 的 overlapped）
        match file.kind() {
            Kind::Stream(Stream::Pipe) => return Err(Status::INVALID_PARAMETER),
            Kind::Stream(_) => return Err(Status::INVALID_DEVICE_REQUEST),
            _ => file.storage().set_position(at),
        }
    }
    Ok(())
}

/// `NtSetInformationFile` 改文件尾（第 20 类）、分配量（第 19 类）（真 Windows 的答案，q_eof.h，ADR 0243）：
/// 先照 [`information_file`] 的先后（给的长度不到 8 C0000004，/eof_short_length；多了不管，/eof_long_length）；
/// 再看权限：要写数据的，只读、只追加、只有写属性的都是 C0000022（/eof_read_only、/eof_append_only、/eof_write_attributes_only）；
/// 文件夹 C000000D（/eof_folder）；值是负的、比 [`LARGEST_FILE`] 大 C000000D（/eof_negative、/eof_huge、/eof_max）。
/// 失败时 IO_STATUS_BLOCK 不动，成功时 Information 是 0
pub fn set_end<H: Host>(
    handles: &Handles<Object<H>>,
    memory: &impl Memory,
    call: FileInformation,
) -> Result<(), Status> {
    let size = |class| matches!(class, FILE_END_OF_FILE_INFORMATION | FILE_ALLOCATION_INFORMATION).then_some(8);
    let (file, access) = information_file(handles, memory, call, size, |at, len| memory.can_read(at, len as usize))?;
    if access & FILE_WRITE_DATA == 0 {
        return Err(Status::ACCESS_DENIED);
    }
    // 控制台、NUL 没有文件尾（conopen.c 的 conout_truncate、filefacts2.c 的 cut_missing）
    if matches!(file.kind(), Kind::Stream(Stream::Console(_) | Stream::Null)) {
        return Err(Status::INVALID_DEVICE_REQUEST);
    }
    // 管道也没有（devfile.c 的 pipe）
    if file.is_folder() || file.kind() == Kind::Stream(Stream::Pipe) {
        return Err(Status::INVALID_PARAMETER);
    }
    let value = memory.read_i64(call.buffer).ok_or(Status::ACCESS_VIOLATION)?;
    let value = u64::try_from(value).ok().filter(|value| *value <= LARGEST_FILE).ok_or(Status::INVALID_PARAMETER)?;
    match call.class {
        FILE_END_OF_FILE_INFORMATION => file.storage().set_end(value),
        _ => file.storage().set_allocation(value),
    }
}

/// 设基本信息时留得下的（真 Windows Server 2025，一位一位问的；名字见文档「File Attribute Constants」）：只读、隐藏、系统、存档、临时、
/// 脱机、不建索引，再加上不擦洗 0x20000、总在本地 0x80000、可以不在本地 0x100000。别的位（重解析点 0x400、压缩、稀疏、加密……）
/// 给了不算，照样成功，所以读出来改一位再设回去总是成的
pub const SETTABLE_ATTRIBUTES: u32 = 0x1 | 0x2 | 0x4 | 0x20 | 0x100 | 0x1000 | 0x2000 | 0x2_0000 | 0x8_0000 | 0x10_0000;
/// 建的时候给的留得下的少几样（真 Windows Server 2025，NtCreateFile 一位一位问的）
pub const CREATE_ATTRIBUTES: u32 = 0x1 | 0x2 | 0x4 | 0x20 | 0x100 | 0x1000;
/// 文档「File Attribute Constants」：文件夹、临时
const DIRECTORY: u32 = 0x10;
pub const FILE_ATTRIBUTE_TEMPORARY: u32 = 0x100;
/// 文档「File Attribute Constants」：稀疏，只有 FSCTL_SET_SPARSE 改得了
pub const FILE_ATTRIBUTE_SPARSE_FILE: u32 = 0x200;

/// 设基本信息时程序给的（文档「FILE_BASIC_INFORMATION」：创建、访问、写入、元数据变更 4 个时间，再是属性）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SetBasic {
    /// 要设成的时间（FILETIME：从 1601 年起的 100 纳秒）；0 是不改（第五十二批 /basic_zero）
    pub times: [Option<i64>; 4],
    /// 给了 -1 的：这次不改，以后经这个打开的读写也不再更新它（文档；/basic_*_minus、/basic_nomtime_then_write）
    pub frozen: [bool; 4],
    /// 给了 -2 的：这次不改，前面用 -1 停了的重新开始更新（文档「FILE_BASIC_INFORMATION」；真 Windows Server 2025 答成功、时间不动）
    pub resumed: [bool; 4],
    /// 要设成的属性，去掉了设不了的（[`SETTABLE_ATTRIBUTES`]）；None 是 0，不改（/basic_keep_attrs）。
    /// 整个换掉原来的（/basic_readonly：原来的存档也没了）；只有 NORMAL 是什么都不留（/basic_normal），和别的一起时不算（/basic_hidden_normal）
    pub attributes: Option<u32>,
}

/// 读程序给的 40 个字节（[`SetBasic`]）。比 -2 还小的时间 C000000D（真 Windows Server 2025）；
/// 文件夹位、临时这一位给错了东西的在 [`set_basic`] 里答
pub fn basic_from(bytes: &[u8; 40]) -> Result<SetBasic, Status> {
    let mut how = SetBasic::default();
    for i in 0..4 {
        match i64::from_le_bytes(bytes[i * 8..i * 8 + 8].try_into().unwrap_or_default()) {
            0 => {}
            -1 => how.frozen[i] = true,
            -2 => how.resumed[i] = true,
            time if time < 0 => return Err(Status::INVALID_PARAMETER),
            time => how.times[i] = Some(time),
        }
    }
    let attributes = u32::from_le_bytes(bytes[32..36].try_into().unwrap_or_default());
    how.attributes = (attributes != 0).then_some(attributes & SETTABLE_ATTRIBUTES);
    Ok(how)
}

/// 设基本信息（第 4 类，第五十二批 q_basic.h，2022、2025，64、32 位四份一字不差）：
/// 先看长度，40 个字节，少一个 C0000004、什么都不动（/basic_short），多给的不看（/basic_long）；
/// 再看权限，要写属性，只有读属性、只有同步的都是 C0000022（/basic_ra_only、/basic_sync_only），只有写属性的异步句柄也行（/basic_wa_only）；
/// 给文件设文件夹位 C000000D、什么都不改（/basic_dir_on_file），给文件夹设不算数（/basic_dir_on_dir）；
/// 给文件夹设临时这一位也是 C000000D、什么都不改（真 Windows Server 2025）。
/// 成功时 Information 是 0
pub fn set_basic<H: Host>(
    handles: &Handles<Object<H>>,
    memory: &impl Memory,
    call: FileInformation,
) -> Result<(), Status> {
    let size = |class| (class == FILE_BASIC_INFORMATION).then_some(40);
    let (file, access) = information_file(handles, memory, call, size, |at, len| memory.can_read(at, len as usize))?;
    if access & FILE_WRITE_ATTRIBUTES == 0 {
        return Err(Status::ACCESS_DENIED);
    }
    let mut bytes = [0u8; 40];
    if !memory.read(call.buffer, &mut bytes) {
        return Err(Status::ACCESS_VIOLATION);
    }
    let how = basic_from(&bytes)?;
    let wrong = if file.is_folder() { FILE_ATTRIBUTE_TEMPORARY } else { DIRECTORY };
    if u32::from_le_bytes([bytes[32], bytes[33], bytes[34], bytes[35]]) & wrong != 0 {
        return Err(Status::INVALID_PARAMETER);
    }
    file.storage().set_basic(how)
}

/// 打开着的文件：句柄指着的那个
pub type OpenFile<H> = std::sync::Arc<File<<H as Host>::File>>;

/// 改名要改成什么（文档「FILE_RENAME_INFORMATION」）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rename {
    /// 已经有这个名字时换掉它
    pub replace: bool,
    /// 名字从哪个打开的文件夹算起，0 是名字从头写起
    pub root: Handle,
    pub name: Vec<u16>,
}

/// 64 位的 FILE_RENAME_INFORMATION：替换不替换在 0（一个字节的 BOOLEAN，和 4 个字节的 Flags 同一处）、根在 8、
/// 名字的字节数在 16、名字从 20 起；连补齐一共 24 个字节。
const RENAME_NAME_AT: usize = 20;
const RENAME_SIZE: u32 = 24;

/// 名字比给的长度长（/rename_name_past_length）、没有名字（fclasses.c 的 set_10、11、65、72）、末尾半个字
/// （namelen.c 的 *_half）都答 C000000D。
pub fn rename_from(bytes: &[u8]) -> Result<Rename, Status> {
    let field = |at: usize, len: usize| bytes.get(at..at + len).ok_or(Status::INFO_LENGTH_MISMATCH);
    let replace = field(0, 1)?[0] != 0;
    let root = u64::from_le_bytes(field(8, 8)?.try_into().unwrap());
    let size = u32::from_le_bytes(field(16, 4)?.try_into().unwrap()) as usize;
    if size == 0 || !size.is_multiple_of(2) {
        return Err(Status::INVALID_PARAMETER);
    }
    let name = bytes.get(RENAME_NAME_AT..RENAME_NAME_AT + size).ok_or(Status::INVALID_PARAMETER)?;
    Ok(Rename {
        replace,
        root: root as Handle,
        name: name.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect(),
    })
}

/// `NtSetInformationFile` 改名的前一半：先后照 [`information_file`]，再要句柄有删除的权限（C0000022），最后读名字和怎么替换。
/// 真的改名（找目标、动 Mac 上的文件）在外面做。
pub fn rename<H: Host>(
    handles: &Handles<Object<H>>,
    memory: &impl Memory,
    call: FileInformation,
) -> Result<(OpenFile<H>, Rename, LinkHow), Status> {
    let size = |class| matches!(class, FILE_RENAME_INFORMATION | FILE_RENAME_INFORMATION_EX).then_some(RENAME_SIZE);
    let (file, access) = information_file(handles, memory, call, size, |at, len| memory.can_read(at, len as usize))?;
    if access & DELETE == 0 {
        return Err(Status::ACCESS_DENIED);
    }
    let mut bytes = vec![0; call.length as usize];
    if !memory.read(call.buffer, &mut bytes) {
        return Err(Status::ACCESS_VIOLATION);
    }
    let to = rename_from(&bytes)?;
    let how = LinkHow::given(&bytes, &to, call.class == FILE_RENAME_INFORMATION_EX, RENAME_FLAGS);
    Ok((file, to, how))
}

/// 改名、建硬链接时怎么对待已经有的目标（第 65、72 类的 Flags，文档「FILE_RENAME_INFORMATION」「FILE_LINK_INFORMATION」；
/// 第 10、11 类只有替换不替换）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LinkHow {
    /// FILE_LINK_REPLACE_IF_EXISTS（1）：换掉已经有的
    pub replace: bool,
    /// FILE_LINK_POSIX_SEMANTICS（2）：和替换一起，目标还开着也换，开着的句柄照旧用原来的
    pub posix: bool,
    /// FILE_LINK_IGNORE_READONLY_ATTRIBUTE（0x40）：和替换一起，只读的也换
    pub ignore_read_only: bool,
    /// 有文档没列的位：找到目标以后答 C00000BB（[`LINK_FLAGS`]）
    pub unknown: bool,
}

/// 文档列的 Flags：替换 1、POSIX 2、不继承存储保留区 8、存储保留区那几个 0x10、0x20、0x80、0x100（Mac 上没有存储保留区，不做什么）、
/// 忽略只读 0x40。别的位 C00000BB，找到目标以后才说、IO_STATUS_BLOCK 也写（第五十六批 /link2_ex_unknown_flag）
pub const LINK_FLAGS: u32 = 0x1 | 0x2 | 0x8 | 0x10 | 0x20 | 0x40 | 0x80 | 0x100;
/// 改名的多一位：不跟着新文件夹的「留在本机」（4，网盘那种占位文件的），Mac 上没有。别的位一样答 C00000BB（Rename/bit_*）
pub const RENAME_FLAGS: u32 = LINK_FLAGS | 0x4;

impl LinkHow {
    /// `known` 是文档给这一类列的位（[`LINK_FLAGS`]、[`RENAME_FLAGS`]）
    pub fn from_flags(flags: u32, known: u32) -> LinkHow {
        LinkHow {
            replace: flags & 1 != 0,
            posix: flags & 2 != 0,
            ignore_read_only: flags & 0x40 != 0,
            unknown: flags & !known != 0,
        }
    }

    /// 程序给的那块（[`rename_from`] 读过，够长）里写的：`flags` 是带 Flags 的那一类，不然只有替换不替换
    fn given(bytes: &[u8], to: &Rename, flags: bool, known: u32) -> LinkHow {
        match bytes.first_chunk() {
            Some(first) if flags => LinkHow::from_flags(u32::from_le_bytes(*first), known),
            _ => LinkHow { replace: to.replace, ..LinkHow::default() },
        }
    }
}

/// `NtSetInformationFile` 建硬链接的前一半（ADR 0254、0256）：照 [`information_file`] 查，读名字和怎么替换。不看句柄的权限：
/// 只有同步权限的也能建（第五十五批 /link_sync）
pub fn link<H: Host>(
    handles: &Handles<Object<H>>,
    memory: &impl Memory,
    call: FileInformation,
) -> Result<(OpenFile<H>, Rename, LinkHow), Status> {
    let size = |class| matches!(class, FILE_LINK_INFORMATION | FILE_LINK_INFORMATION_EX).then_some(RENAME_SIZE);
    let (file, _) = information_file(handles, memory, call, size, |at, len| memory.can_read(at, len as usize))?;
    let mut bytes = vec![0; call.length as usize];
    if !memory.read(call.buffer, &mut bytes) {
        return Err(Status::ACCESS_VIOLATION);
    }
    let to = rename_from(&bytes)?;
    let how = LinkHow::given(&bytes, &to, call.class == FILE_LINK_INFORMATION_EX, LINK_FLAGS);
    Ok((file, to, how))
}

/// 设成关掉时删除要怎么做（文档「FILE_DISPOSITION_INFORMATION_EX」的 Flags）：
/// `delete` 删不删（第 13 类的 DeleteFile、第 64 类的 FILE_DISPOSITION_DELETE 1，0 是不删、取消前面设的）；
/// `posix` 照 POSIX 删（2）：设的那个句柄一关名字就没了，别的句柄还开着也是；`ignore_read_only` 只读的也删（0x10）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dispose {
    pub delete: bool,
    pub posix: bool,
    pub ignore_read_only: bool,
}

/// 程序设的是哪一样
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disposing {
    /// 名字删不删
    Name(Dispose),
    /// 打开时带的 FILE_DELETE_ON_CLOSE 还算不算（第 64 类带了 FILE_DISPOSITION_ON_CLOSE）
    OnClose(bool),
}

const DISPOSE_DELETE: u32 = 1;
const DISPOSE_POSIX: u32 = 2;
const DISPOSE_IGNORE_READ_ONLY: u32 = 0x10;
/// 查映像 section（FILE_DISPOSITION_FORCE_IMAGE_SECTION_CHECK）：只是附带的，删不删照 DELETE（/dispose2_ex_4）
const DISPOSE_FORCE_IMAGE_SECTION_CHECK: u32 = 4;
/// 说的是打开时带的 FILE_DELETE_ON_CLOSE（FILE_DISPOSITION_ON_CLOSE）：单给是不算了，关了文件留着，和 DELETE 一起给是照旧算
/// （真 Windows Server 2025）。没带的，单给什么都不改（/dispose2_ex_8），一起给是 C00000BB（/dispose2_ex_9）
const DISPOSE_ON_CLOSE: u32 = 8;

/// 第 13 类要 1 个字节、第 64 类要 4 个（真 Windows：给 0 个、第 64 类给 1 个都是 C0000004，/dispose_len0、/dispose_ex_short；
/// 第 13 类给 4 个照第一个字节，/dispose_len4）
fn dispose_size(class: u32) -> Option<u32> {
    match class {
        FILE_DISPOSITION_INFORMATION => Some(1),
        FILE_DISPOSITION_INFORMATION_EX => Some(4),
        _ => None,
    }
}

/// 从程序给的那几个字节读出要怎么做。第 64 类别的标志没问过，答还没做
pub fn dispose_from(class: u32, bytes: &[u8]) -> Result<Disposing, Status> {
    if class == FILE_DISPOSITION_INFORMATION {
        let delete = *bytes.first().ok_or(Status::INFO_LENGTH_MISMATCH)? != 0;
        return Ok(Disposing::Name(Dispose { delete, posix: false, ignore_read_only: false }));
    }
    let flags = u32::from_le_bytes(bytes.get(..4).and_then(|b| b.try_into().ok()).ok_or(Status::INFO_LENGTH_MISMATCH)?);
    let known = DISPOSE_DELETE
        | DISPOSE_POSIX
        | DISPOSE_IGNORE_READ_ONLY
        | DISPOSE_FORCE_IMAGE_SECTION_CHECK
        | DISPOSE_ON_CLOSE;
    if flags & !known != 0 {
        return Err(Status::NOT_IMPLEMENTED);
    }
    let delete = flags & DISPOSE_DELETE != 0;
    if flags & DISPOSE_ON_CLOSE != 0 {
        return Ok(Disposing::OnClose(delete));
    }
    Ok(Disposing::Name(Dispose {
        delete,
        posix: delete && flags & DISPOSE_POSIX != 0,
        ignore_read_only: flags & DISPOSE_IGNORE_READ_ONLY != 0,
    }))
}

/// 设成关掉时删除（NtSetInformationFile 第 13、64 类，第五十一批，ADR 0249）。先看类和长度（不够是 C0000004，IOSB 不动），
/// 再看放的地方、句柄（关了的是 C0000008），要有 DELETE 权限（没有是 C0000022，文件夹只有列的权限也是，/dispose_folder_list_only）。
/// 只读的文件、不空的文件夹由 [`Storage::dispose`] 答（C0000121、C0000101）。成功时 Information 是 0
pub fn dispose<H: Host>(
    handles: &Handles<Object<H>>,
    memory: &impl Memory,
    call: FileInformation,
) -> Result<(), Status> {
    let (file, access) =
        information_file(handles, memory, call, dispose_size, |at, len| memory.can_read(at, len as usize))?;
    if access & DELETE == 0 {
        return Err(Status::ACCESS_DENIED);
    }
    let mut bytes = [0; 4];
    let need = dispose_size(call.class).unwrap_or(4) as usize;
    if !memory.read(call.buffer, &mut bytes[..need]) {
        return Err(Status::ACCESS_VIOLATION);
    }
    match dispose_from(call.class, &bytes[..need])? {
        Disposing::Name(how) => file.storage().dispose(how),
        Disposing::OnClose(delete) => file.storage().delete_on_close(delete),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// piperoot.c：设备、根目录、NUL 三张表不能混用。
    #[test]
    fn device_information_depends_on_the_open() {
        let pipe = Kind::Stream(Stream::Pipe);
        let null = Kind::Stream(Stream::Null);
        for class in [4, 5, 6, 8, 14, 16, 18, 35] {
            let device = matches!(class, 8 | 16);
            let nul = device || class == 5;
            assert_eq!(check_device_class(pipe, true, class), device.then_some(()).ok_or(Status::INVALID_PARAMETER));
            assert_eq!(check_device_class(null, false, class), nul.then_some(()).ok_or(Status::INVALID_INFO_CLASS));
            assert_eq!(
                check_device_class(pipe, false, class),
                (class != 35).then_some(()).ok_or(Status::INVALID_PARAMETER)
            );
            assert_eq!(check_device_class(Kind::Folder, false, class), Ok(()));
        }
    }

    /// 设基本信息给的 40 个字节（第五十二批）：0 不改，-1 冻住，-2 不再冻住，属性去掉设不了的位，0 是不改属性
    /// fclasses.c 的两种位数：bad_handle 也先辨认能不能查、至少要多长。
    #[test]
    fn query_classes_differ_between_native_and_wow64() {
        for class in [1, 10, 20, 65, 72, 81] {
            assert_eq!(query_size(class, false), Err(Status::INVALID_INFO_CLASS));
            assert_eq!(query_size(class, true), Err(Status::NOT_IMPLEMENTED));
        }
        assert_eq!((query_size(47, false), query_size(47, true)), (Ok(16), Ok(8)));
        assert_eq!((query_size(51, false), query_size(51, true)), (Ok(1), Ok(1)));
        assert_eq!((query_size(54, false), query_size(54, true)), (Ok(12), Ok(12)));
        assert_eq!((query_size(75, false), query_size(75, true)), (Ok(4), Err(Status::NOT_IMPLEMENTED)));
    }

    #[test]
    fn basic_settings_read_like_the_answers() {
        let bytes = |times: [i64; 4], attributes: u32| {
            let mut out = [0u8; 40];
            for (i, t) in times.iter().enumerate() {
                out[i * 8..i * 8 + 8].copy_from_slice(&t.to_le_bytes());
            }
            out[32..36].copy_from_slice(&attributes.to_le_bytes());
            out
        };
        assert_eq!(basic_from(&bytes([0; 4], 0)), Ok(SetBasic::default()));
        let mark = 132_537_600_000_000_000;
        let how = basic_from(&bytes([mark, -1, 0, mark + 1], 0)).unwrap();
        assert_eq!((how.times, how.frozen), ([Some(mark), None, None, Some(mark + 1)], [false, true, false, false]));
        for (given, kept) in [
            (1, 1),
            (2, 2),
            (0x20, 0x20),
            (0x80, 0),
            (0x82, 2),
            (0x10, 0),
            (0x12, 2),
            (0x2125, 0x2125),
            // 链接读出来的加一位设回去；别的设不了的（真 Windows Server 2025）
            (0x422, 0x22),
            (0x400, 0),
            (0x40, 0),
            (0xffff_ffef, 0x1a_3127),
        ] {
            assert_eq!(basic_from(&bytes([0; 4], given)).unwrap().attributes, Some(kept), "属性 {given:#x}");
        }
        let how = basic_from(&bytes([-2, 0, -1, -2], 0)).unwrap();
        assert_eq!((how.times, how.frozen), ([None; 4], [false, false, true, false]));
        assert_eq!(how.resumed, [true, false, false, true]);
        for time in [-3, -1000, i64::MIN] {
            assert_eq!(basic_from(&bytes([0, 0, time, 0], 0)), Err(Status::INVALID_PARAMETER), "{time}");
        }
    }

    /// 真 Windows Server 2025：指着文件的链接自己 0x420、文件夹的 0x410，标记都是 A000000C；断了的链接、要的是文件夹时先答链接自己是文件
    #[test]
    fn symbolic_links_carry_their_tag_and_a_broken_one_is_a_file() {
        assert_eq!([0x420, 0x410, 0x401].map(|a| reparse_tag(a, false)), [IO_REPARSE_TAG_SYMLINK; 3]);
        assert_eq!(reparse_tag(0x410, true), IO_REPARSE_TAG_MOUNT_POINT);
        assert_eq!([0x20, 0x10, 0x16, 0x80, 0].map(|a| reparse_tag(a, false)), [0; 5]);
        let mut basic = [0u8; 40];
        basic[32..36].copy_from_slice(&0x410u32.to_le_bytes());
        assert_eq!(tag_of(&basic, false), 0xA000_000C);
        use Disposition::*;
        assert_eq!(dangling(Want::Folder, Create), Err(Status::OBJECT_NAME_COLLISION));
        for disposition in [Supersede, Open, OpenIf, Overwrite, OverwriteIf] {
            assert_eq!(dangling(Want::Folder, disposition), Err(Status::NOT_A_DIRECTORY), "{disposition:?}");
            for want in [Want::File, Want::Either] {
                assert_eq!(dangling(want, disposition), Ok(()));
            }
        }
    }

    /// 文档「FILE_FS_SIZE_INFORMATION」「FILE_FS_FULL_SIZE_INFORMATION」的摆法：第 3 类的扇区在 16、20，第 7 类的在 24、28
    #[test]
    fn capacity_is_laid_out_like_the_documents() {
        let c = Capacity {
            total: 0x1111,
            caller_free: 0x22,
            actual_free: 0x33,
            sectors_per_unit: 8,
            bytes_per_sector: 512,
        };
        let lay = |class| {
            let answer = capacity_answer(class, c);
            let mut buffer = vec![0xa5; 40];
            answer.lay_out(&mut buffer);
            (answer.size, buffer)
        };
        let (size, three) = lay(FILE_FS_SIZE_INFORMATION);
        assert_eq!(size, 24);
        assert_eq!(&three[..24], &[0x11, 0x11, 0, 0, 0, 0, 0, 0, 0x22, 0, 0, 0, 0, 0, 0, 0, 8, 0, 0, 0, 0, 2, 0, 0]);
        assert!(three[24..].iter().all(|&b| b == 0xa5));
        let (size, seven) = lay(FILE_FS_FULL_SIZE_INFORMATION);
        assert_eq!(size, 32);
        assert_eq!((seven[8], seven[16], seven[24], seven[29]), (0x22, 0x33, 8, 2));
        assert!(seven[32..].iter().all(|&b| b == 0xa5));
    }

    /// 第五十一批：第 13 类只看第一个字节（给 4 个也是），第 64 类的 Flags：1 删、0 不删、3 照 POSIX 删、0x11 只读的也删
    #[test]
    fn disposition_reads_one_byte_or_the_flags() {
        let plain = |delete| Disposing::Name(Dispose { delete, posix: false, ignore_read_only: false });
        assert_eq!(dispose_from(13, &[1]), Ok(plain(true)));
        assert_eq!(dispose_from(13, &[0]), Ok(plain(false)));
        assert_eq!(dispose_from(13, &[1, 0, 0, 0]), Ok(plain(true)));
        assert_eq!(dispose_from(13, &[]), Err(Status::INFO_LENGTH_MISMATCH));
        assert_eq!(dispose_from(64, &1u32.to_le_bytes()), Ok(plain(true)));
        assert_eq!(dispose_from(64, &0u32.to_le_bytes()), Ok(plain(false)));
        assert_eq!(
            dispose_from(64, &3u32.to_le_bytes()),
            Ok(Disposing::Name(Dispose { delete: true, posix: true, ignore_read_only: false }))
        );
        assert_eq!(
            dispose_from(64, &0x11u32.to_le_bytes()),
            Ok(Disposing::Name(Dispose { delete: true, posix: false, ignore_read_only: true }))
        );
        // 不删的时候 POSIX 没有意思
        assert_eq!(dispose_from(64, &2u32.to_le_bytes()), Ok(plain(false)));
        assert_eq!(dispose_from(64, &[1]), Err(Status::INFO_LENGTH_MISMATCH));
        // 第五十三批（/dispose2_ex_4、_8、_9）：4（查映像 section）只是附带的；8（ON_CLOSE）说的是打开时带的关时删除，
        // 没带的答什么由文件那边看
        assert_eq!(dispose_from(64, &4u32.to_le_bytes()), Ok(plain(false)));
        assert_eq!(dispose_from(64, &5u32.to_le_bytes()), Ok(plain(true)));
        assert_eq!(dispose_from(64, &8u32.to_le_bytes()), Ok(Disposing::OnClose(false)));
        assert_eq!(dispose_from(64, &9u32.to_le_bytes()), Ok(Disposing::OnClose(true)));
        assert_eq!(dispose_from(64, &0x20u32.to_le_bytes()), Err(Status::NOT_IMPLEMENTED));
        assert_eq!((dispose_size(13), dispose_size(64), dispose_size(14)), (Some(1), Some(4), None));
    }

    fn rename_bytes(replace: u8, root: u64, name: &str, extra: usize) -> Vec<u8> {
        let units: Vec<u16> = name.encode_utf16().collect();
        let mut bytes = vec![0u8; RENAME_NAME_AT + units.len() * 2 + extra];
        bytes[0] = replace;
        bytes[8..16].copy_from_slice(&root.to_le_bytes());
        bytes[16..20].copy_from_slice(&(units.len() as u32 * 2).to_le_bytes());
        for (i, u) in units.iter().enumerate() {
            bytes[RENAME_NAME_AT + i * 2..][..2].copy_from_slice(&u.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn names_are_a_length_then_utf16() {
        // 第 9 类（ADR 0254）：4 个字节的字节数，再是不带结尾 0 的 UTF-16；放不下写放得下的，长度照全的
        let (whole, status) = name_bytes("\\d\\y.dat", 64);
        assert_eq!(status, Status::SUCCESS);
        assert_eq!(&whole[..4], &16u32.to_le_bytes());
        assert_eq!(whole.len(), 20);
        let (part, status) = name_bytes("\\d\\y.dat", 9);
        assert_eq!((status, part.len(), &part[..4]), (Status::BUFFER_OVERFLOW, 8, &16u32.to_le_bytes()[..]));
        // 管道的单数个字节也写满（Pipe/name_room_9）
        let (part, status) = pipe_name_bytes("\\d\\y.dat", 9);
        assert_eq!((status, part.len(), &part[..4]), (Status::BUFFER_OVERFLOW, 9, &16u32.to_le_bytes()[..]));
    }

    #[test]
    fn rename_reads_replace_root_and_name_at_their_offsets() {
        let got = rename_from(&rename_bytes(1, 0x44, "\\??\\C:\\r1.txt", 0)).unwrap();
        assert!(got.replace);
        assert_eq!(got.root, 0x44);
        assert_eq!(String::from_utf16(&got.name).unwrap(), "\\??\\C:\\r1.txt");
        // 替换不替换只看第一个字节，后面三个是 Flags 的高位
        let mut bytes = rename_bytes(0, 0, "a", 4);
        bytes[1] = 1;
        assert!(!rename_from(&bytes).unwrap().replace);
    }

    /// 第 65 类看 4 个字节的 Flags，第 10 类只看头一个字节（Rename/old_2、old_100）；改名比建硬链接多认一位（bit_4、bit_200）
    #[test]
    fn rename_flags_are_read_only_from_the_ex_class() {
        let how = |flags: u32, ex| {
            let mut bytes = rename_bytes(0, 0, "x", 0);
            bytes[..4].copy_from_slice(&flags.to_le_bytes());
            LinkHow::given(&bytes, &rename_from(&bytes).unwrap(), ex, RENAME_FLAGS)
        };
        let replace = LinkHow { replace: true, ..LinkHow::default() };
        assert_eq!((how(2, false), how(0x100, false), how(0x243, false)), (replace, LinkHow::default(), replace));
        assert_eq!(how(3, true), LinkHow { posix: true, ..replace });
        assert_eq!(how(0x43, true), LinkHow { posix: true, ignore_read_only: true, ..replace });
        assert_eq!(how(0x1bc, true), LinkHow::default());
        assert!(how(0x200, true).unknown && how(0x8000_0003, true).unknown);
        assert!(LinkHow::from_flags(4, LINK_FLAGS).unknown);
    }

    #[test]
    fn rename_name_longer_than_what_was_given_is_refused() {
        let mut bytes = rename_bytes(0, 0, "abcdef", 0);
        bytes.truncate(RENAME_NAME_AT + 4);
        assert_eq!(rename_from(&bytes), Err(Status::INVALID_PARAMETER));
        assert_eq!(rename_from(&bytes[..12]), Err(Status::INFO_LENGTH_MISMATCH));
    }

    #[test]
    fn standard_information_fills_24_bytes_with_zero_padding() {
        let file = Standard { allocation: 0x1000, end_of_file: 8, links: 1, delete_pending: false, directory: false };
        let mut want = [0u8; 24];
        want[1] = 0x10;
        want[8] = 8;
        want[16] = 1;
        assert_eq!(file.bytes(), want);
        let folder = Standard { allocation: 0, end_of_file: 0, links: 1, delete_pending: true, directory: true };
        assert_eq!(&folder.bytes()[16..], &[1, 0, 0, 0, 1, 1, 0, 0]);
    }

    #[test]
    fn create_checks_what_open_does_and_more() {
        const READ: u32 = 0x8000_0000 | SYNCHRONIZE;
        let make = |access, options, disposition| create_options(access, 7, options, disposition);
        assert_eq!(make(READ, 0x41, 1), Err(Status::INVALID_PARAMETER), "两种都要");
        assert_eq!(make(READ, 0x20, 6), Err(Status::INVALID_PARAMETER), "disposition 大于 5");
        assert_eq!(make(READ, 0x20, u32::MAX), Err(Status::INVALID_PARAMETER));
        for disposition in [0, 4, 5] {
            assert_eq!(make(READ, 0x21, disposition), Err(Status::INVALID_PARAMETER), "文件夹不能 {disposition}");
            assert!(make(READ, 0x20, disposition).is_ok());
        }
        for disposition in [1, 2, 3] {
            assert_eq!(make(READ, 0x21, disposition).unwrap().open.want, Want::Folder);
        }
        assert_eq!(make(READ, 0x1060, 1), Err(Status::INVALID_PARAMETER), "关上时删要有 DELETE");
        let delete = make(DELETE | SYNCHRONIZE, 0x1060, 1).unwrap();
        assert!(delete.delete_on_close);
        assert_eq!(delete.disposition, Disposition::Open);
        // GENERIC_ALL 换出来的有 DELETE
        assert!(make(0x1000_0000 | SYNCHRONIZE, 0x1020, 1).unwrap().delete_on_close);
        assert!(!make(READ, 0x20, 2).unwrap().delete_on_close);
    }

    #[test]
    fn what_to_do_follows_the_real_answers() {
        use Disposition::*;
        let all = [Supersede, Open, Create, OpenIf, Overwrite, OverwriteIf];
        let open = |empty| Action::Open { empty };
        let want = |existing: Option<bool>, d| match (existing, d) {
            (Some(_), Create) | (Some(true), Overwrite | OverwriteIf | Supersede) => Err(Status::OBJECT_NAME_COLLISION),
            (Some(_), Open | OpenIf) => Ok((open(false), 1)),
            (Some(false), Overwrite | OverwriteIf) => Ok((open(true), 3)),
            (Some(false), Supersede) => Ok((open(true), 0)),
            (None, Open | Overwrite) => Err(Status::OBJECT_NAME_NOT_FOUND),
            (None, _) => Ok((Action::Make, 2)),
        };
        for existing in [None, Some(false), Some(true)] {
            for d in all {
                assert_eq!(decide(d, existing), want(existing, d), "{existing:?} {d:?}");
            }
        }
    }

    #[test]
    fn generic_rights_become_file_rights() {
        assert_eq!(file_access(0x8000_0000), FILE_GENERIC_READ);
        assert_eq!(file_access(0x4000_0000 | SYNCHRONIZE), FILE_GENERIC_WRITE);
        assert_eq!(file_access(0x2000_0000), FILE_GENERIC_EXECUTE);
        assert_eq!(file_access(0x1000_0000), FILE_ALL_ACCESS);
        // MAXIMUM_ALLOWED 换成全部权限（/access_values 的 maximum，ADR 0294）
        assert_eq!(file_access(0x0200_0000 | SYNCHRONIZE), FILE_ALL_ACCESS);
        assert_eq!(file_access(FILE_WRITE_DATA), FILE_WRITE_DATA);
    }

    #[test]
    fn open_options_follow_the_flags() {
        let open = |options| open_options(0x8000_0000 | SYNCHRONIZE, 7, options).unwrap();
        assert_eq!(
            open(FILE_SYNCHRONOUS_IO_NONALERT),
            Open { access: FILE_GENERIC_READ, keeps_position: true, want: Want::Either, share: 7, mode: 0x20 }
        );
        assert!(open(FILE_SYNCHRONOUS_IO_ALERT).keeps_position);
        assert!(!open(0).keeps_position);
        assert_eq!(open(FILE_DIRECTORY_FILE).want, Want::Folder);
        assert_eq!(open(FILE_NON_DIRECTORY_FILE).want, Want::File);
        assert_eq!(open_options(0x8000_0000, 7, FILE_SYNCHRONOUS_IO_ALERT), Err(Status::INVALID_PARAMETER));
    }

    /// 打开方式只记写穿、只顺着读、不经缓存、两种同步；随机访问、关掉时删除不记（/mode_values、/mode_delete_on_close，ADR 0294）
    #[test]
    fn mode_keeps_only_what_windows_reports() {
        let mode = |options| open_options(0x8010_0000, 7, options).unwrap().mode;
        assert_eq!(mode(0), 0);
        assert_eq!(mode(0x20), 0x20);
        assert_eq!(mode(0x10), 0x10);
        assert_eq!(mode(0x2e), 0x2e);
        assert_eq!(mode(0x820), 0x20);
        assert_eq!(mode(0x1020), 0x20);
        assert_eq!(mode(0x20_0060), 0x20);
    }

    /// 全部信息：前 96 个字节接名字；放不下写到放得下为止，名字长度照全的写，答 80000005（/all_104、/all_one_short）
    #[test]
    fn all_information_cuts_the_name() {
        let fixed = vec![7u8; ALL_NAME_AT];
        let (whole, status) = all_bytes(fixed.clone(), "\\ab", 200);
        assert_eq!((whole.len(), status), (96 + 4 + 6, Status::SUCCESS));
        assert_eq!(whole[96..100], 6u32.to_le_bytes());
        let (cut, status) = all_bytes(fixed.clone(), "\\ab", 104);
        assert_eq!((cut.len(), status), (104, Status::BUFFER_OVERFLOW));
        assert_eq!(cut[96..100], 6u32.to_le_bytes(), "名字长度照全的写");
        let (cut, status) = all_bytes(fixed, "\\ab", 104 + 2);
        assert_eq!((cut.len(), status, &cut[100..106]), (106, Status::SUCCESS, &b"\\\0a\0b\0"[..]));
    }

    /// fclasses 两卷的 volume_1，7 个 UTF-16 单元。给奇数个字节，Information 也能是奇数。
    #[test]
    fn volume_label_short_answers() {
        let id = Identity { file: 9, volume: 3, volume_created: 5 };
        let label = "项目资料📁夹";
        let wide: Vec<_> = label.encode_utf16().flat_map(u16::to_le_bytes).collect();
        for room in 24..=80 {
            let (bytes, status) = volume_bytes(&id, label, room);
            assert_eq!(status, if room < 32 { Status::BUFFER_OVERFLOW } else { Status::SUCCESS });
            assert_eq!(bytes.len(), room.min(32) as usize, "给 {room} 字节");
            assert_eq!(bytes[12..16], 14u32.to_le_bytes());
            assert_eq!(bytes[18..], wide[..bytes.len() - 18]);
        }
    }

    /// 卷的第 1 类：卷名放不下答 80000005、长度照全的写；第 5 类：名字长度是写进去了多少（/volume_24、/attribute_16）
    #[test]
    fn volume_and_file_system_names() {
        let id = Identity { file: 9, volume: 0x8000_0001_1234_5678, volume_created: 5 };
        let (bytes, status) = volume_bytes(&id, "Windows", 24);
        assert_eq!((bytes.len(), status), (24, Status::BUFFER_OVERFLOW));
        assert_eq!(
            (&bytes[8..12], &bytes[12..16], bytes[16]),
            (&0x1234_5678u32.to_le_bytes()[..], &14u32.to_le_bytes()[..], 1)
        );
        let (bytes, status) = volume_bytes(&id, "Windows", 128);
        assert_eq!((bytes.len(), status), (32, Status::SUCCESS));
        let (bytes, status) = volume_bytes(&id, "", 24);
        assert_eq!((bytes.len(), status), (18, Status::SUCCESS), "卷名是空的");
        let (bytes, status) = file_system_bytes(16);
        assert_eq!(
            (bytes.len(), status, bytes[8..12].to_vec()),
            (16, Status::BUFFER_OVERFLOW, 4u32.to_le_bytes().to_vec())
        );
        let (bytes, status) = file_system_bytes(64);
        assert_eq!((bytes.len(), status, &bytes[12..]), (20, Status::SUCCESS, &b"N\0T\0F\0S\0"[..]));
    }
}
