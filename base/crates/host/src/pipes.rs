// SPDX-License-Identifier: LGPL-2.1-or-later
//! 命名管道在 Mac 上怎么连（ADR 0173）：一个实例是一对连着的套接字（[`files::socket_pair`]）。
//! 建实例的拿一头；另一头在这里等着，第一个打开另一端的拿走。规矩（行不行、答什么）在 `base_nt::pipe`。
//!
//! 实例跟着建它的那一端走：那一端的句柄都关了，等着的另一头也跟着关，名字表里只留一个指不到东西的弱引用，下次用到时扫掉。
//!
//! 断开再连（DisconnectNamedPipe、ConnectNamedPipe，v5-23，`tools/nt-answers/q_listen.h`）：断开时新建一对套接字，
//! 用 `dup2` 把建实例那一端的 fd 原地换成新的一头（句柄、MacFile 都不用变），老的客户端那头的对面就关了；
//! 新的另一头留着，但要等建实例的那一端再等连接（ConnectNamedPipe）才让人连（`async_already`：断开以后没等就连不上）。
//! 每断开一次，「第几次连接」加 1：等连接的看到号变了，就以 C00000B0 收场（`disconnect_while_waiting`）；
//! 客户端那头记着自己连的是第几次，写的时候对面没了、号又对不上，就是被断开了，答 C00000B0（`client_after_disconnect` 233），
//! 不是对面关了（C00000B1，232）。

use crate::files::{self, MacFile};
use base_nt::file::{File, Open};
use base_nt::pipe::{self, Facts, Shape};
use base_nt::Status;
use std::collections::HashMap;
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::sync::{Arc, Condvar, Mutex, PoisonError, Weak};

/// 一个实例。`facts` 是建它的那一端的样子，两头的第 5、24 类照它答。
#[derive(Debug)]
pub struct Instance {
    state: Mutex<State>,
    /// 有人连上了、断开了：等连接的醒过来看
    changed: Condvar,
    facts: Facts,
    /// 管道的名字，头一个实例建的时候写的样子（后来的实例、来连的换大小写写也还是它，Pipe/name_second_instance）
    name: Arc<[u16]>,
    /// 同名的一共几个还在（每个实例拿着一份，拿着的就是还在的）
    siblings: Arc<()>,
}

#[derive(Debug)]
struct State {
    /// 还没人连上时，另一头在这里等着
    other_end: Option<OwnedFd>,
    /// 让不让人连：刚建出来的让；断开以后不让，等建实例的那一端再等连接
    open: bool,
    /// 第几次连接，每断开一次加 1
    connection: u64,
}

/// 管道的一端带着什么：建实例的那一端带着实例；打开的那一端记着实例和连的是第几次
#[derive(Debug)]
pub enum End {
    Server(Arc<Instance>),
    Client(Weak<Instance>, u64),
    /// 父进程交过来的一头：实例在父进程那边，这里只知道名字
    Inherited(Arc<[u16]>),
}

impl End {
    /// 查名字（`NtQueryInformationFile` 第 9 类）答的：反斜杠加名字；建实例的那一端关了以后，另一端答空的
    /// （Pipe/name_after_server_left）。没有名字的管道（文档「CreatePipe」）也答空的（Pipe/name_anonymous_0）：
    /// 借来的 kernelbase 给它起的名字以 `Win32.Pipes.` 开头，不答出来
    pub fn name(&self) -> Vec<u16> {
        let name = match self {
            End::Server(instance) => instance.name.clone(),
            End::Client(instance, _) => match instance.upgrade() {
                Some(instance) => instance.name.clone(),
                None => return Vec::new(),
            },
            End::Inherited(name) => name.clone(),
        };
        const NAMELESS: &str = "Win32.Pipes.";
        if name.is_empty() || name.iter().copied().take(NAMELESS.len()).eq(NAMELESS.encode_utf16()) {
            return Vec::new();
        }
        std::iter::once(u16::from(b'\\')).chain(name.iter().copied()).collect()
    }
}

/// 等连接的结果
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listen {
    /// 等的时候不用等：对面已经连着（535）
    Connected,
    /// 对面连上又关了（232）
    Closing,
    /// 要等
    Wait(u64),
}

impl Instance {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 还没人连上（读、写答 C00000B3，NtCreateNamedPipeFile/read_listening、write_listening）
    pub fn listening(&self) -> bool {
        let state = self.state();
        state.other_end.is_some() && state.open
    }

    /// 断开了，还没再等连接（disconnected_server）
    pub fn disconnected(&self) -> bool {
        let state = self.state();
        state.other_end.is_some() && !state.open
    }

    /// 同名的实例现在有几个（two_instances）
    pub fn siblings(&self) -> u32 {
        // 表里自己还有一份
        Arc::strong_count(&self.siblings).saturating_sub(1).max(1) as u32
    }

    /// 现在是第几次连接
    pub fn connection(&self) -> u64 {
        self.state().connection
    }

    /// 开始等连接（ConnectNamedPipe）。断开了的这时才让人连。`closed` 是对面连上以后又关了没有
    pub fn listen(&self, closed: impl FnOnce() -> bool) -> Listen {
        let mut state = self.state();
        if state.other_end.is_none() {
            return if closed() { Listen::Closing } else { Listen::Connected };
        }
        state.open = true;
        Listen::Wait(state.connection)
    }

    /// 等到有人连上（PipeListen/sync_wait、async_connected）；等的时候被断开了答 C00000B0（disconnect_while_waiting）
    pub fn wait_connected(&self, connection: u64) -> Result<(), Status> {
        let mut state = self.state();
        loop {
            if state.connection != connection {
                return Err(Status::PIPE_DISCONNECTED);
            }
            if state.other_end.is_none() {
                return Ok(());
            }
            state = self.changed.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// 断开（DisconnectNamedPipe）：`server` 是建实例那一端的 fd，原地换成新的一对套接字的一头。
    /// 新的另一头留着，不让人连；第几次连接加 1，叫醒等着的
    pub fn disconnect(&self, server: RawFd) -> Result<(), Status> {
        let (mine, other) = files::socket_pair().map_err(|_| Status::NO_MEMORY)?;
        let mut state = self.state();
        // 安全：两个都是打开的 fd；dup2 原地换掉 server，不另起号，用着它的句柄不用变
        if unsafe { libc::dup2(mine.as_raw_fd(), server) } < 0 {
            return Err(Status::UNSUCCESSFUL);
        }
        // dup2 出来的 fd 不带 FD_CLOEXEC：补上，不然之后起的子进程都拿着它，老客户端那头的对面一直开着
        // 安全：server 刚换好，是打开的 fd
        unsafe { libc::fcntl(server, libc::F_SETFD, libc::FD_CLOEXEC) };
        state.other_end = Some(other);
        state.open = false;
        state.connection += 1;
        self.changed.notify_all();
        Ok(())
    }
}

struct Pipe {
    shape: Shape,
    name: Arc<[u16]>,
    instances: Vec<Weak<Instance>>,
    siblings: Arc<()>,
}

impl Pipe {
    /// 扫掉建它的那一端已经关了的实例，返回还在的几个
    fn alive(&mut self) -> u32 {
        self.instances.retain(|instance| instance.strong_count() > 0);
        self.instances.len() as u32
    }
}

/// 这个进程的命名管道，按名字（不分大小写）找。
#[derive(Default)]
pub struct Pipes(Mutex<HashMap<Vec<u16>, Pipe>>);

/// 名字不分大小写（NtCreateNamedPipeFile/unlimited_upper_case、open_inbound_upper_case）。只问过英文字母，别的照原样
fn key(name: &[u16]) -> Vec<u16> {
    name.iter().map(|&c| if (u16::from(b'a')..=u16::from(b'z')).contains(&c) { c - 32 } else { c }).collect()
}

impl Pipes {
    /// `NtCreateNamedPipeFile`：建一个实例，返回这一端和 IO_STATUS_BLOCK 的 Information。
    pub fn create(&self, name: &[u16], call: &pipe::Create, open: Open) -> Result<(File<MacFile>, u64), Status> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let key = key(name);
        let existing = match all.get_mut(&key) {
            Some(found) => match found.alive() {
                0 => None,
                alive => Some((found.shape, alive)),
            },
            None => None,
        };
        let information = pipe::decide(existing, call)?;
        let (mine, other) = files::socket_pair().map_err(|_| Status::NO_MEMORY)?;
        let shape = Shape { share: call.share, most: call.most };
        let pipe = all.entry(key).or_insert_with(|| Pipe {
            shape,
            name: name.into(),
            instances: Vec::new(),
            siblings: Arc::default(),
        });
        if existing.is_none() {
            // 原来的实例都没了：这个名字照新的这个定下来
            pipe.shape = shape;
            pipe.name = name.into();
        }
        let facts = call.facts(pipe.shape, true);
        let instance = Arc::new(Instance {
            state: Mutex::new(State { other_end: Some(other), open: true, connection: 0 }),
            changed: Condvar::new(),
            facts,
            name: pipe.name.clone(),
            siblings: pipe.siblings.clone(),
        });
        let file = files::wrap_pipe_end(mine, open.keeps_position, facts, End::Server(instance.clone()))
            .map_err(|_| Status::NO_MEMORY)?;
        pipe.instances.push(Arc::downgrade(&instance));
        Ok((file, information))
    }

    /// 打开另一端（`NtOpenFile`、`NtCreateFile` 用管道的名字）：拿走一个还没人连的实例等着的那一头。
    pub fn open(&self, name: &[u16], open: Open) -> Result<File<MacFile>, Status> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // 没有这个名字、实例都关了：C0000034（/open_missing、/open_after_close）
        let pipe = match all.get_mut(&key(name)) {
            Some(pipe) => pipe,
            None => return Err(Status::OBJECT_NAME_NOT_FOUND),
        };
        if pipe.alive() == 0 {
            return Err(Status::OBJECT_NAME_NOT_FOUND);
        }
        pipe::other_end_allowed(pipe.shape, open.access)?;
        let waiting = pipe.instances.iter().filter_map(Weak::upgrade).find_map(|instance| {
            let mut state = instance.state();
            if !state.open {
                return None;
            }
            let fd = state.other_end.take();
            instance.changed.notify_all();
            fd.map(|fd| (fd, instance.facts, Arc::downgrade(&instance), state.connection))
        });
        // 实例都有人连着了，连过又走了的也算（/open_other_end_again、/open_after_writer_left）；断开了还没再等的也连不上
        let (fd, facts, instance, connection) = waiting.ok_or(Status::PIPE_NOT_AVAILABLE)?;
        // 另一端只记着实例（弱引用）：实例只跟着建它的那一端走
        let facts = Facts { server: false, ..facts };
        files::wrap_pipe_end(fd, open.keeps_position, facts, End::Client(instance, connection))
            .map_err(|_| Status::NO_MEMORY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base_nt::file::{Standard, Storage};

    /// 第四十二批 standard_quota_13：建的一头、打开的一头都答分配量 0x4000、待删；打开的一头写了 ab，
    /// 建的一头文件尾是 2，写的一头还是 0
    #[test]
    fn both_ends_of_a_named_pipe_answer_standard_information() {
        let call = pipe::Create {
            access: 0x8000_0000 | 0x100 | 0x10_0000,
            share: 2,
            disposition: 3,
            options: 0x20,
            pipe_type: 0,
            read_mode: 0,
            most: 1,
            inbound: 0x1000,
            outbound: 0x3000,
            timeout: true,
        };
        let how = pipe::check(&call).unwrap();
        let pipes = Pipes::default();
        let name: Vec<u16> = "keainie-standard".encode_utf16().collect();
        let (server, _) = pipes.create(&name, &call, how).unwrap();
        let open = Open {
            access: 0x4000_0000 | 0x100 | 0x10_0000,
            keeps_position: true,
            want: base_nt::file::Want::File,
            share: 7,
            mode: 0x20,
        };
        let client = pipes.open(&name, open).unwrap();
        let at = |end_of_file| Standard {
            allocation: 0x4000,
            end_of_file,
            links: 1,
            delete_pending: true,
            directory: false,
        };
        assert_eq!(server.storage().standard(), Ok(at(0)));
        assert_eq!(client.storage().standard(), Ok(at(0)));
        let data = b"ab";
        client.storage().write_here(data.as_ptr() as u64, 2).unwrap();
        assert_eq!(server.storage().standard(), Ok(at(2)));
        assert_eq!(client.storage().standard(), Ok(at(0)));
    }

    fn listening_pipe(name: &str) -> (Pipes, Vec<u16>, File<MacFile>, Open) {
        let call = pipe::Create {
            access: 0xC000_0000 | 0x100 | 0x10_0000,
            share: 3,
            disposition: 3,
            options: 0x20,
            pipe_type: 0,
            read_mode: 0,
            most: 1,
            inbound: 512,
            outbound: 512,
            timeout: true,
        };
        let how = pipe::check(&call).unwrap();
        let pipes = Pipes::default();
        let name: Vec<u16> = name.encode_utf16().collect();
        let (server, _) = pipes.create(&name, &call, how).unwrap();
        let open = Open {
            access: 0xC000_0000 | 0x100 | 0x10_0000,
            keeps_position: true,
            want: base_nt::file::Want::File,
            share: 3,
            mode: 0x20,
        };
        (pipes, name, server, open)
    }

    /// q_listen.h 在这一层的样子：刚建出来就让人连；断开以后连不上，再等连接才连得上；断开时等着的以 C00000B0 收场；
    /// 老的客户端那头写，答 C00000B0（233），对面关了才是 C00000B1
    #[test]
    fn disconnecting_closes_the_client_and_waits_for_the_next_listen() {
        let (pipes, name, server, open) = listening_pipe("keainie-disconnect");
        let instance = server.storage().instance().unwrap().clone();
        let client = pipes.open(&name, open).unwrap();
        assert_eq!(instance.listen(|| false), Listen::Connected);
        assert_eq!(server.storage().disconnect_pipe(), Some(Ok(())));
        // 换上的新 fd 照样不传给子进程（dup2 出来的 fd 不带 FD_CLOEXEC，漏给子进程的话老客户端那头的对面一直开着）
        let fd = server.storage().raw();
        // 安全：只读 fd 的标志
        assert_ne!(unsafe { libc::fcntl(fd, libc::F_GETFD) } & libc::FD_CLOEXEC, 0);
        // 断开以后、再等以前：连不上，读写答「还没人连」也不对，只是不让连
        assert!(!instance.listening());
        assert_eq!(pipes.open(&name, open).err(), Some(Status::PIPE_NOT_AVAILABLE));
        let data = b"x";
        assert_eq!(client.storage().write_here(data.as_ptr() as u64, 1), Err(Status::PIPE_DISCONNECTED));
        // 再等：让人连了；等着的时候又断开，等的那次以 C00000B0 收场
        let Listen::Wait(connection) = instance.listen(|| false) else { panic!("该等") };
        assert!(instance.listening());
        let (tell, waited) = std::sync::mpsc::channel();
        {
            let instance = instance.clone();
            std::thread::spawn(move || tell.send(instance.wait_connected(connection)));
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert_eq!(server.storage().disconnect_pipe(), Some(Ok(())));
        assert_eq!(waited.recv_timeout(std::time::Duration::from_secs(2)), Ok(Err(Status::PIPE_DISCONNECTED)));
        // 再等、有人来连：等到了，数据照走
        let Listen::Wait(connection) = instance.listen(|| false) else { panic!("该等") };
        let again = pipes.open(&name, open).unwrap();
        assert_eq!(instance.wait_connected(connection), Ok(()));
        again.storage().write_here(b"hi".as_ptr() as u64, 2).unwrap();
        let mut got = [0u8; 2];
        assert_eq!(server.storage().read_here(got.as_mut_ptr() as u64, 2), Ok(2));
        assert_eq!(&got, b"hi");
        // 建实例的那一端关了（不是断开）：写答 C00000B1（232）
        drop(server);
        drop(instance);
        assert_eq!(again.storage().write_here(b"x".as_ptr() as u64, 1), Err(Status::PIPE_CLOSING));
    }

    /// 名字是头一个实例建的时候写的样子，两头都答它；建实例的那一端关了，另一端答空的；借来的 kernelbase 给没有名字的管道
    /// 起的名字不答；交给子进程的那一头还认得（tools/nt-answers/q_pipename.c）
    #[test]
    fn both_ends_know_the_name_of_the_pipe() {
        let text = |file: &File<MacFile>| String::from_utf16(&file.storage().pipe_name().unwrap()).unwrap();
        let (pipes, _, server, open) = listening_pipe("Keainie.A\\b");
        let client = pipes.open(&"KEAINIE.a\\B".encode_utf16().collect::<Vec<_>>(), open).unwrap();
        assert_eq!((text(&server), text(&client)), ("\\Keainie.A\\b".into(), "\\Keainie.A\\b".into()));
        let (fd, passed) = files::to_inherit(&server);
        let child = files::wrap_inherited(fd.try_clone_to_owned().unwrap(), passed, 0).unwrap();
        assert_eq!(text(&child), "\\Keainie.A\\b");
        drop(server);
        assert_eq!(text(&client), "");
        let (_, _, nameless, _) = listening_pipe("Win32.Pipes.00000104.00000001");
        assert_eq!(text(&nameless), "");
    }
}
