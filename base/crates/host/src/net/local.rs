// SPDX-License-Identifier: LGPL-2.1-or-later
//! 微软「AF_UNIX comes to Windows」、afunix.c。本机地址见 man 4 unix。
//! 文件只用来占名字，用它的设备号和 inode 找本环境的短地址。一直拿着 fd 防止 inode 重用。
//! 不读文件内容，不接收程序指定的 Mac 地址。两端都核对用户和本环境的进程表。
use super::*;
use std::{
    fs,
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, FileTypeExt, MetadataExt},
    },
    path::PathBuf,
};

fn home() -> Option<PathBuf> {
    crate::base_folder_from(|n| std::env::var_os(n))
}
pub(super) fn identity(fd: RawFd) -> Option<u32> {
    let (mut uid, mut gid, mut pid) = (0, 0, 0i32);
    let mut size = 4;
    // 安全：打开着的本地套接字，三个接收位置归这里，进程号是 pid_t。
    unsafe {
        if libc::getpeereid(fd, &mut uid, &mut gid) != 0
            || uid != libc::geteuid()
            || libc::getsockopt(fd, libc::SOL_LOCAL, libc::LOCAL_PEERPID, (&raw mut pid).cast(), &mut size) != 0
        {
            return None;
        }
    }
    let mac = u32::try_from(pid).ok().filter(|&id| id != 0)?;
    if mac != std::process::id() && !crate::shared::Present::at(&home()?).has(mac) {
        return None;
    }
    Some(base_nt::process::id_from_mac(mac))
}

#[derive(Debug)]
pub(super) struct Endpoint {
    id: (u64, u64),
    path: PathBuf,
    _marker: OwnedFd,
    _ticket: Option<crate::files::remains::Ticket>,
}
impl Drop for Endpoint {
    fn drop(&mut self) {
        // 真机关闭后原文件仍在，只撤销本机监听地址。
        listeners().remove(&self.id);
        let _ = fs::remove_file(&self.path);
    }
}

// afunix.c「先关带址接」「先关无址接」：Mac 在断开后可能只答用户，不答
// LOCAL_PEERPID。趁 connect 还没返回，叫监听者先接到自己的队里，照旧让内核
// 证明身份。不信客户报的进程号，不在程序的数据流里插字节。
fn listeners() -> MutexGuard<'static, BTreeMap<(u64, u64), Weak<Socket>>> {
    static ALL: Mutex<BTreeMap<(u64, u64), Weak<Socket>>> = Mutex::new(BTreeMap::new());
    ALL.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn remember_clients(id: (u64, u64)) {
    let listener = listeners().get(&id).and_then(Weak::upgrade);
    let Some(listener) = listener else { return };
    let mut state = listener.state();
    if state.closed || state.phase != Phase::Listening || state.local.as_ref().is_none_or(|ep| ep.id != id) {
        return;
    }
    // 同时连来的按 Mac 给的次序排。程序一直不来接也要给 fd 数目封顶。
    for _ in state.deferred.len()..128 {
        let Some(Ok((fd, peer))) = mac::accept(listener.fd) else { break };
        if let Ok(client) = Incoming::new(fd, peer, socket::AF_UNIX) {
            state.deferred.push_back(client);
        }
    }
    drop(state);
    // 内核里的可读事件可能已经消失，让先挂着的 accept、select 也看见队列。
    listener.look_again(0);
}

fn address(id: (u64, u64), bind: bool) -> Result<(PathBuf, Vec<u8>), Status> {
    let denied = Status::ACCESS_DENIED;
    let home = home().ok_or(denied)?;
    let name = format!("{:016x}", crate::shared::mix(id));
    let mut dir = home.join("unix");
    // man 4 unix：sun_path 要给结尾零留一字节。和 peer 一样，长环境名改在用户临时目录按环境分开。
    if dir.join(&name).as_os_str().len() > 103 {
        let m = fs::metadata(&home).map_err(|_| denied)?;
        dir = std::env::temp_dir().join(format!("u{:016x}", crate::shared::mix((m.dev(), m.ino()))));
    }
    let path = dir.join(name);
    if path.as_os_str().len() > 103 {
        return Err(Status::INVALID_PARAMETER);
    }
    if bind {
        match fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err(denied),
        }
    }
    // 安全：geteuid 只问当前进程。
    let uid = unsafe { libc::geteuid() };
    let m = fs::symlink_metadata(&dir).map_err(|_| status::REFUSED)?;
    if !m.is_dir() || m.uid() != uid || m.mode() & 0o077 != 0 {
        return Err(denied);
    }
    if !bind {
        let node = fs::symlink_metadata(&path).map_err(|_| status::REFUSED)?;
        if !node.file_type().is_socket() || node.uid() != uid {
            return Err(status::REFUSED);
        }
    }
    let mut bytes = vec![0, libc::AF_UNIX as u8];
    bytes.extend(path.as_os_str().as_bytes());
    bytes.push(0);
    bytes[0] = bytes.len() as u8;
    Ok((path, bytes))
}

impl Socket {
    pub(crate) fn bind_local(&self, marker: &crate::files::MacFile) -> Result<(), Status> {
        let id = marker.id().ok_or(Status::ACCESS_DENIED)?;
        let (path, bytes) = address(id, true)?;
        let kept = marker.duplicate_fd()?;
        let (mut state, c) = self.made()?;
        if c.family != socket::AF_UNIX || state.bound {
            return Err(Status::INVALID_PARAMETER);
        }
        // 安全：地址是本环境刚算好的，长度已查，fd 在锁里有效。
        if unsafe { libc::bind(self.fd, bytes.as_ptr().cast(), bytes.len() as _) } != 0 {
            let e = std::io::Error::last_os_error();
            if crate::verbose() {
                eprintln!("底座：绑定本地套接字：{e}")
            }
            return Err(if e.kind() == std::io::ErrorKind::AddrInUse { status::IN_USE } else { Status::ACCESS_DENIED });
        }
        listeners().insert(id, self.me.clone());
        let _ticket = path.symlink_metadata().ok().and_then(|m| crate::files::remains::track(&path, &m));
        state.local = Some(Box::new(Endpoint { id, path, _marker: kept, _ticket }));
        state.bound = true;
        Ok(())
    }
    pub(crate) fn connect_local(self: &Arc<Self>, id: (u64, u64)) -> Result<(), Status> {
        let (_, bytes) = address(id, false)?;
        let (mut state, c) = self.made()?;
        if c.family != socket::AF_UNIX {
            return Err(Status::ACCESS_VIOLATION);
        }
        if state.phase == Phase::Connected {
            return Err(status::CONNECTED);
        }
        if state.phase != Phase::Fresh {
            return Err(Status::INVALID_PARAMETER);
        }
        // 安全：同 bind_local。未监听、关闭后再连都是 10061（afunix.c）。
        if unsafe { libc::connect(self.fd, bytes.as_ptr().cast(), bytes.len() as _) } != 0 {
            return Err(status::REFUSED);
        }
        let Some(pid) = identity(self.fd) else {
            // 安全：只关闭刚连的两端收发，不向无法验证的进程交数据。
            unsafe { libc::shutdown(self.fd, libc::SHUT_RDWR) };
            return Err(Status::ACCESS_DENIED);
        };
        state.peer_pid = Some(pid);
        state.bound = true;
        self.connected(&mut state);
        self.tell(&mut state, flag::CONNECT, Status::SUCCESS);
        self.settle(&mut state);
        drop(state);
        let mac = base_nt::process::mac_from_id(pid);
        if mac == std::process::id() {
            remember_clients(id);
        } else {
            #[cfg(target_arch = "x86_64")]
            let _ = crate::peer::local_connected(mac, id);
        }
        Ok(())
    }

    pub(crate) fn local_pid(&self) -> Result<u32, Status> {
        let (state, c) = self.made()?;
        if c.family != socket::AF_UNIX || state.phase != Phase::Connected {
            return Err(Status::NOT_SUPPORTED);
        }
        state.peer_pid.ok_or(Status::NOT_SUPPORTED)
    }
}
