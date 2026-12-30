// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0321、0376：登记和接手时认准同一份盘符表、同一本进度。
use super::{has_line, ALIASES, MARK, MIXED, PREVIOUS};
use std::fs::File;
use std::io;
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

/// Apple open(2)、fstat(2)、lstat(2)：O_NOFOLLOW 不挡硬链接。和旧单留底一样，只认
/// 没有别名的普通文件。读过的句柄留到收尾，免得换件后文件号被重用。
pub(super) struct Record {
    path: PathBuf,
    file: File,
    stamp: Stamp,
    pub(super) data: Vec<u8>,
}

// Apple stat(2)、futimens(2)：同一个文件也会被改写，文件长度和写入时间都可以不变。
// 只在打开和自己落笔后重记状态改变时间。读回、改名或清理前仍要核对名字和链接数。
#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp(u64, i64, i64);

impl Stamp {
    fn of(info: &std::fs::Metadata) -> Self {
        Self(info.len(), info.ctime(), info.ctime_nsec())
    }
}

impl Record {
    const FLAGS: i32 = libc::O_NOFOLLOW | libc::O_NONBLOCK;

    // ADR 0318、0321，Apple open(2)：盘符表、进度本和留底都含路径，和注册表账本同权限。
    pub(super) fn create(path: &Path) -> io::Result<File> {
        File::options().read(true).write(true).create_new(true).mode(0o600).open(path)
    }

    pub(super) fn settle(&self) -> io::Result<()> {
        super::settled(&self.file)
    }

    fn identity_of(info: &std::fs::Metadata) -> io::Result<(u64, u64)> {
        if !info.is_file() || info.nlink() != 1 {
            return Err(io::Error::other("续装记录不是单独的普通文件"));
        }
        Ok((info.dev(), info.ino()))
    }

    pub(super) fn identity(&self) -> io::Result<(u64, u64)> {
        Self::identity_of(&self.file.metadata()?)
    }

    pub(super) fn published(path: &Path, file: File, data: Vec<u8>) -> io::Result<Self> {
        let stamp = Stamp::of(&Self::check_copy(path, &file, &data)?);
        Ok(Self { path: path.to_owned(), file, stamp, data })
    }

    pub(super) fn check(&self) -> io::Result<()> {
        self.check_stamp(self.stamp)
    }

    fn check_stamp(&self, stamp: Stamp) -> io::Result<()> {
        let named = self.path.symlink_metadata()?;
        if Stamp::of(&named) != stamp || Self::identity_of(&named)? != self.identity()? {
            return Err(io::Error::other("续装记录已被改写或替换"));
        }
        Ok(())
    }

    /// ADR 0321 第 3 条，Apple pread(2)、fstat(2)。自己写完也会改变状态时间，不能拿
    /// 新时间证明文件里只有这次写入。比对整本，连上次的进度也不能在这一次写入时被改掉。
    pub(super) fn check_copy(path: &Path, file: &File, data: &[u8]) -> io::Result<std::fs::Metadata> {
        let before = file.metadata()?;
        if before.len() != data.len() as u64 {
            return Err(io::Error::other("续装记录已被改写或替换"));
        }
        let mut buffer = [0; 16384];
        let mut offset = 0;
        for part in data.chunks(buffer.len()) {
            let buf = &mut buffer[..part.len()];
            file.read_exact_at(buf, offset)?;
            if buf != part {
                return Err(io::Error::other("续装记录已被改写或替换"));
            }
            offset += part.len() as u64;
        }
        let named = path.symlink_metadata()?;
        let own = file.metadata()?;
        if Stamp::of(&before) != Stamp::of(&own) || Self::identity_of(&named)? != Self::identity_of(&own)? {
            return Err(io::Error::other("续装记录已被改写或替换"));
        }
        Ok(own)
    }

    /// ADR 0321 第 3 条：写进留好的那一格。第一版没有格子，末尾可能只写了半条，从最后一条完整进度后接。
    pub(super) fn write_note(&mut self, file: &File, end: usize, note: super::Note) -> io::Result<()> {
        let bytes = super::reboot::note(note);
        file.write_all_at(&bytes, end as u64)?;
        #[cfg(test)]
        super::tests::writing::change(&self.path, super::tests::writing::Point::Note(note.at))?;
        super::settled(file)?;
        if self.data.len() < end + bytes.len() {
            self.data.resize(end + bytes.len(), 0);
        }
        self.data[end..end + bytes.len()].copy_from_slice(&bytes);
        self.stamp = Stamp::of(&Self::check_copy(&self.path, &self.file, &self.data)?);
        Ok(())
    }

    pub(super) fn read(path: &Path) -> io::Result<Option<Self>> {
        use std::io::Read;
        let info = match path.symlink_metadata() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            other => other?,
        };
        let stamp = Stamp::of(&info);
        let before = Self::identity_of(&info)?;
        let file = File::options().read(true).custom_flags(Self::FLAGS).open(path)?;
        let mut record = Self { path: path.to_owned(), file, stamp, data: Vec::new() };
        if record.identity()? != before {
            return Err(io::Error::other("打开时续装记录已被替换"));
        }
        record.file.read_to_end(&mut record.data)?;
        record.check()?;
        Ok(Some(record))
    }

    pub(super) fn table(path: PathBuf, previous: Option<(u64, u64)>) -> io::Result<Self> {
        let table = Self::open_table(path, previous)?;
        if !table.recognizable() || (previous.is_some() && table.data.is_empty()) {
            return Err(io::Error::other("认不出盘符表的开头"));
        }
        Ok(table)
    }

    fn open_table(path: PathBuf, previous: Option<(u64, u64)>) -> io::Result<Self> {
        if let Some(table) = Self::read(&path)? {
            let id = table.identity()?;
            if previous.is_some_and(|old| old != id) {
                return Err(io::Error::other("登记过的盘符表已被替换"));
            }
            return Ok(table);
        }
        if previous.is_some() {
            return Err(io::Error::other("登记过的盘符表已不在原处"));
        }
        match Self::create(&path) {
            Ok(file) => Self::published(&path, file, Vec::new()),
            // Apple open(2)：另一个登记者先建好了，从头读它写过的行。
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Self::read(&path)?.ok_or(e),
            Err(e) => Err(e),
        }
    }

    /// Apple open(2)：读的时候不要求能写。要写时再开，核对两个句柄和当前的名字。
    pub(super) fn writer(&self, append: bool) -> io::Result<File> {
        self.check()?;
        let file = File::options().write(true).append(append).custom_flags(Self::FLAGS).open(&self.path)?;
        if Self::identity_of(&file.metadata()?)? != self.identity()? {
            return Err(io::Error::other("写入时续装记录已被替换"));
        }
        Ok(file)
    }

    pub(super) fn add(&mut self, line: &[u8]) -> io::Result<()> {
        if has_line(&self.data, line) {
            return Ok(());
        }
        // ADR 0370：不能把 Y 盘接在 C 盘没写完的行尾。
        if !self.data.is_empty() && !self.data.ends_with(b"\n") {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "盘符表末行不全"));
        }
        self.append_line(line)
    }

    /// Apple write(2)、lseek(2)：O_APPEND 只管一次写的位置。短写不能另起一次补后半行。
    /// ADR 0321 第 4 条、0370：自己写也会改状态时间。别人可以在前后加整行，
    /// 但旧行（包括这次刚记的其他盘）不能变，本行也必须在这把写句柄写到的位置。
    pub(super) fn append_line(&mut self, line: &[u8]) -> io::Result<()> {
        use std::io::{Read, Seek, Write};
        let mut writer = self.writer(true)?;
        #[cfg(test)]
        super::tests::rows::before_write(&self.path)?;
        if writer.write(line)? != line.len() {
            return Err(io::Error::new(io::ErrorKind::WriteZero, "盘符表没写完"));
        }
        let end = writer.stream_position()?;
        #[cfg(test)]
        super::tests::rows::after_write(&self.path, line)?;
        let stamp = Stamp::of(&self.file.metadata()?);
        self.file.rewind()?;
        let mut data = Vec::new();
        self.file.read_to_end(&mut data)?;
        self.check_stamp(stamp)?;
        if !data.ends_with(b"\n") || !Self::table_bytes(&data) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "盘符表读不回整行"));
        }
        if !data.starts_with(&self.data) {
            self.block_changed_drives(&mut writer, data)?;
            return Err(io::Error::new(io::ErrorKind::InvalidData, "追加时原来的盘符记录已改变"));
        }
        let before = data.get(..end as usize).and_then(|part| part.strip_suffix(line));
        if !before.is_some_and(|part| part.len() >= self.data.len() && (part.is_empty() || part.ends_with(b"\n"))) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "盘符表读不回整行"));
        }
        self.data = data;
        self.stamp = stamp;
        Ok(())
    }

    /// ADR 0321 第 3、4 条、0370、0376：拒绝新登记后，旧单或进度本仍会用这份表。
    /// 原来记过的盘变成了另一处能认领的目录，补一行只有盘符的记录，让接手者跳过该盘。
    /// 版本或混写记号丢了则整单留底。只接在同一个文件读回的完整表后，不改原文。
    fn block_changed_drives(&self, writer: &mut File, mut data: Vec<u8>) -> io::Result<()> {
        use std::io::Write;
        let mut extra = Vec::new();
        if [MARK, PREVIOUS, MIXED, ALIASES].iter().any(|tag| has_line(&self.data, tag) && !has_line(&data, tag)) {
            extra.extend_from_slice(MIXED);
        } else {
            let known = super::recorded_letters(&self.data);
            for drive in (b'A'..=b'Z').filter(|d| known >> (d - b'A') & 1 != 0) {
                let Some(now) = super::drive_row(&data, drive) else { continue };
                if now.get(1) == Some(&b' ') && super::drive_row(&self.data, drive) != Some(now) {
                    extra.extend([drive, b'\n']);
                }
            }
        }
        if extra.is_empty() {
            return Ok(());
        }
        Self::check_copy(&self.path, &self.file, &data)?;
        if writer.write(&extra)? != extra.len() {
            return Err(io::Error::new(io::ErrorKind::WriteZero, "盘符表没写完"));
        }
        super::settled(writer)?;
        data.extend(extra);
        Self::check_copy(&self.path, &self.file, &data)?;
        Ok(())
    }

    // ADR 0321、0370、0376。只有首行像版本号不能认领，正文也要是盘符或 Root::line。
    // 旧版只有绝对路径。路径保留 Mac 上的原字节，不按空格或 UTF-8 拆开。
    pub(super) fn recognizable(&self) -> bool {
        Self::table_bytes(&self.data)
    }

    fn table_bytes(data: &[u8]) -> bool {
        let marker = |line: &[u8]| [MARK, PREVIOUS, MIXED].contains(&line);
        let mut lines = data.split_inclusive(|&b| b == b'\n');
        if !lines.next().is_none_or(marker) {
            return false;
        }
        lines.all(|line| {
            if marker(line) || line == ALIASES {
                return true;
            }
            // ADR 0370。新盘只写了盘符或一段身份就中断，其他盘的完整行仍可核对。
            // add 拒绝接着写，path_of 仍按盘逐行比全文，残行不能拿来认盘。
            match line.strip_suffix(b"\n").unwrap_or(line) {
                [b'A'..=b'Z'] | [b'A'..=b'Z', b' ', b'/', ..] => true,
                [b'A'..=b'Z', b' ', rest @ ..] => {
                    let Some(end) = rest.iter().position(|&b| b == b' ') else {
                        return !line.ends_with(b"\n") && rest.iter().all(|b| matches!(b, b'0'..=b'9' | b':' | b'-'));
                    };
                    let Ok(id) = std::str::from_utf8(&rest[..end]) else { return false };
                    let mut fields = id.split(':');
                    rest[end..].starts_with(b" /")
                        && fields.next().is_some_and(|s| s.parse::<u64>().is_ok())
                        && fields.next().is_some_and(|s| s.parse::<u64>().is_ok())
                        && fields.next().is_some_and(|s| s.parse::<i64>().is_ok())
                        && fields.next().is_none()
                }
                _ => false,
            }
        })
    }

    pub(super) fn remove_table(table: Option<Self>) -> io::Result<()> {
        if let Some(table) = table.filter(Self::recognizable) {
            table.remove()?;
        }
        Ok(())
    }

    pub(super) fn remove(&self) -> io::Result<()> {
        self.check()?;
        std::fs::remove_file(&self.path)
    }
}
