// SPDX-License-Identifier: LGPL-2.1-or-later
//! 微软「Using SO_REUSEADDR and SO_EXCLUSIVEADDRUSE」、httpd.c 的 taken、takes。
//! Mac 开了 SO_REUSEADDR 以后，全地址和具体地址不互挡。每个端口用一个字节的 OFD 锁
//! （man fcntl）：具体地址拿读锁，全地址独占拿写锁。相同地址的重用仍交给 bind。
//! 同一个打开上的锁互相不挡，进程内另数读锁。进程没了，Mac 自己放。
use super::*;
use std::os::unix::fs::OpenOptionsExt;

/// httpd.c 的 takes：只监听回环的服务也要占整个端口。这里的地址只给锁用。
pub(super) fn reservation(address: Address, kind: i32, exclusive: bool, reserve_all: bool) -> Result<Address, Status> {
    if !reserve_all {
        return Ok(address);
    }
    if !exclusive || !address.is_loopback() || address.no_port() || kind != SOCK_STREAM {
        return Err(Status::INVALID_PARAMETER);
    }
    match address {
        Address::V4 { port, .. } => Ok(Address::V4 { port, ip: [0; 4] }),
        Address::V6 { port, .. } => Ok(Address::V6 { port, ip: [0; 16], flow: [0; 4], scope: 0 }),
        _ => Err(Status::INVALID_PARAMETER),
    }
}

#[derive(Debug)]
pub(super) struct Ports {
    file: std::fs::File,
    // 0 表示独占，正数是具体地址有几个套接字。
    held: Mutex<BTreeMap<i64, usize>>,
}

#[derive(Debug)]
pub(super) struct Claim<'a>(&'a Ports, i64);

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        let mut held = self.0.held.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = held.get_mut(&self.1) {
            if *count > 1 {
                *count -= 1;
                return;
            }
            held.remove(&self.1);
            let _ = crate::shared::ofd(self.0.file.as_raw_fd(), self.1, libc::F_UNLCK, false);
        }
    }
}

impl Ports {
    pub(super) fn open(path: &std::path::Path) -> Result<Self, Status> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)
            .map_err(|_| Status::INSUFFICIENT_RESOURCES)?;
        Ok(Self { file, held: Mutex::default() })
    }

    pub(super) fn take(&self, address: &Address, kind: i32, exclusive: bool) -> Result<Option<Claim<'_>>, Status> {
        let all = address.is_any();
        if all && !exclusive {
            return Ok(None);
        }
        let port = match address {
            Address::V4 { port, .. } | Address::V6 { port, .. } => u16::from_be_bytes(*port),
            Address::UnixUnnamed => return Ok(None),
        };
        let byte =
            i64::from(port) | i64::from(kind == SOCK_STREAM) << 16 | i64::from(address.family() == AF_INET6) << 17;
        let error = if all { status::IN_USE } else { Status::ACCESS_DENIED };
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = held.get_mut(&byte) {
            if all || *count == 0 {
                return Err(error);
            }
            *count += 1;
        } else {
            let how = if all { libc::F_WRLCK } else { libc::F_RDLCK };
            crate::shared::ofd(self.file.as_raw_fd(), byte, how, false).map_err(|e| match e.raw_os_error() {
                Some(libc::EACCES | libc::EAGAIN) => error,
                _ => Status::INSUFFICIENT_RESOURCES,
            })?;
            held.insert(byte, usize::from(!all));
        }
        Ok(Some(Claim(self, byte)))
    }
}

pub(super) fn take(address: &Address, kind: i32, exclusive: bool) -> Result<Option<Claim<'static>>, Status> {
    if address.no_port() || (address.is_any() && !exclusive) {
        return Ok(None);
    }
    static PORTS: OnceLock<Result<Ports, Status>> = OnceLock::new();
    let ports = PORTS.get_or_init(|| {
        let folder = crate::base_folder_from(|n| std::env::var_os(n)).ok_or(Status::INSUFFICIENT_RESOURCES)?;
        std::fs::create_dir_all(&folder).map_err(|_| Status::INSUFFICIENT_RESOURCES)?;
        Ports::open(&folder.join("bound-ports"))
    });
    ports.as_ref().map_err(|e| *e)?.take(address, kind, exclusive)
}
