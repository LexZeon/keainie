// SPDX-License-Identifier: LGPL-2.1-or-later
//! 作业的系统调用（规矩在 [`base_nt::job`]，文档「Job Objects」；参数照 Wine 的 include/winternl.h，只取接口）。

use super::*;
use base_nt::job::{self, Held, Job};
use base_nt::process::Process as _;
use base_nt::security::Given;

/// 文档「AssignProcessToJobObject」：进程的句柄要 PROCESS_SET_QUOTA 和 PROCESS_TERMINATE
const PROCESS_SET_QUOTA: u32 = 0x100;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 句柄放在哪、权限、OBJECT_ATTRIBUTES（文档「CreateJobObjectW」：名字和事件这些同一个名字空间）
    pub(super) fn create_job(&self, a: &Arguments) -> Status {
        let create = || {
            let given = self.optional_attributes(a)?;
            let flags =
                given.as_ref().map_or_else(HandleFlags::default, |name| HandleFlags::from_attributes(name.flags));
            let name = given.filter(Self::has_name);
            if !self.memory.can_write(a.get(0), 8) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let security = Given::of_attributes(&self.memory, a.get(2))?;
            let job = Object::Job(Arc::new(Held::new())).secure(security);
            let (handle, status) = self.insert_new(name, job, a.get(1) as u32, flags)?;
            self.memory.write(a.get(0), &handle.to_ne_bytes());
            Ok(status)
        };
        create().unwrap_or_else(|status| status)
    }

    /// 句柄放在哪、权限、OBJECT_ATTRIBUTES，和打开事件一样（JB/named_open、named_missing）
    pub(super) fn open_job(&self, a: &Arguments) -> Status {
        self.open_named(a, Kind::Job, a.get(1) as u32)
    }

    /// 要有 `need` 那种权限的作业（JB/no_right_*、wrong_type、bad_job）
    fn job(&self, handle: Handle, need: u32) -> Result<Arc<Job<H::Process>>, Status> {
        match self.handles.get(handle)? {
            Opened { object: Object::Job(_), access } if access & need != need => Err(Status::ACCESS_DENIED),
            Opened { object: Object::Job(held), .. } => Ok(Arc::clone(&held.job)),
            _ => Err(Status::OBJECT_TYPE_MISMATCH),
        }
    }

    fn process_for_job(&self, handle: Handle, need: u32) -> Result<Arc<H::Process>, Status> {
        match handle {
            CURRENT_PROCESS => H::Process::this().map(Arc::new).ok_or(Status::NOT_IMPLEMENTED),
            CURRENT_THREAD => Err(Status::OBJECT_TYPE_MISMATCH),
            handle => match self.handles.get(handle)? {
                Opened { object: Object::Process(_), access } if access & need == 0 => Err(Status::ACCESS_DENIED),
                Opened { object: Object::Process(process), .. } => Ok(process),
                _ => Err(Status::OBJECT_TYPE_MISMATCH),
            },
        }
    }

    /// 作业、进程
    pub(super) fn assign_to_job(&self, a: &Arguments) -> Status {
        let assign = || {
            let job = self.job(a.handle(0), job::JOB_OBJECT_ASSIGN_PROCESS)?;
            // 两样都要
            self.process_for_job(a.handle(1), PROCESS_SET_QUOTA)?;
            job.assign(self.process_for_job(a.handle(1), process::PROCESS_TERMINATE)?)
        };
        assign().err().unwrap_or(Status::SUCCESS)
    }

    /// 进程、作业；作业是空的问在不在随便哪一个里（文档「IsProcessInJob」）
    pub(super) fn is_process_in_job(&self, a: &Arguments) -> Status {
        let ask = || {
            let process =
                self.process_for_job(a.handle(0), PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_QUERY_INFORMATION)?;
            match a.handle(1) {
                0 => process.in_a_job(),
                job => Ok(self.job(job, job::JOB_OBJECT_QUERY)?.contains(&process)),
            }
        };
        match ask() {
            Ok(true) => Status::PROCESS_IN_JOB,
            Ok(false) => Status::PROCESS_NOT_IN_JOB,
            Err(status) => status,
        }
    }

    /// 作业、退出码
    pub(super) fn terminate_job(&self, a: &Arguments) -> Status {
        match self.job(a.handle(0), job::JOB_OBJECT_TERMINATE) {
            Ok(job) => {
                job.terminate(a.get(1) as u32);
                Status::SUCCESS
            }
            Err(status) => status,
        }
    }

    /// 作业、哪一类、放在哪、多大、实际多大放在哪（可以不要）。长度不合时不写（JB/query_*）。
    /// 文档「QueryInformationJobObject」：空句柄问自己所在的作业。嵌套时问最里层。
    pub(super) fn query_job(&self, a: &Arguments) -> Status {
        let (class, length) = (a.get(1) as u32, a.get(3) as u32);
        let query = || {
            // NL/job_11、14：处理器组数组要回报长度。类 11 先看装不装得下一个 WORD。
            if a.get(4) == 0 && (class == 14 || class == 11 && length >= 2) {
                return Err(Status::INVALID_PARAMETER);
            }
            let answer = if a.handle(0) == 0 {
                H::Process::current_job(class, length)
            } else {
                self.job(a.handle(0), job::JOB_OBJECT_QUERY)?.answer(class, length)
            };
            // CL/job_*：通过结构长度检查后才发现类不可查，也回写传入的长度。空数组询长给一个组的大小。
            let (mut bytes, short) = answer.map_err(|status| {
                let size = match (class, status) {
                    (14, Status::BUFFER_TOO_SMALL) => 16,
                    (11 | 14, Status::INVALID_PARAMETER)
                    | (7 | 22..=25 | 27 | 35 | 40 | 41 | 45, Status::INVALID_INFO_CLASS)
                    | (31, Status::NOT_IMPLEMENTED)
                    | (36..=38 | 50, Status(0xc000_0509))
                    | (42, Status::NOT_FOUND) => length,
                    _ => return status,
                };
                if a.get(4) == 0 || self.memory.write(a.get(4), &size.to_le_bytes()) {
                    status
                } else {
                    Status::ACCESS_VIOLATION
                }
            })?;
            // 没挑过处理器的是全部
            if class == job::CORES && bytes[..8] == [0; 8] {
                bytes[..8].copy_from_slice(&self.machine.affinity().to_le_bytes());
            }
            // 这一类只写四十个字节，报的是给的长度（CL/job_5）
            let size = if class == job::SECURITY_LIMITS { length } else { bytes.len() as u32 };
            let written = (bytes.is_empty() || self.memory.write(a.get(2), &bytes))
                && (a.get(4) == 0 || self.memory.write(a.get(4), &size.to_le_bytes()));
            match written {
                false => Err(Status::ACCESS_VIOLATION),
                true if short => Err(Status::BUFFER_OVERFLOW),
                true => Ok(()),
            }
        };
        query().err().unwrap_or(Status::SUCCESS)
    }

    /// 作业、哪一类、在哪、多大
    pub(super) fn set_job(&self, a: &Arguments) -> Status {
        let (class, length) = (a.get(1) as u32, a.get(3) as u32);
        let set = || {
            let job = self.job(a.handle(0), job::JOB_OBJECT_SET_ATTRIBUTES)?;
            // 公开的几类最大是 JOBOBJECT_EXTENDED_LIMIT_INFORMATION 的 144 个字节
            let mut given = vec![0; length.min(1 << 12) as usize];
            if !self.memory.read(a.get(2), &mut given) {
                return Err(Status::ACCESS_VIOLATION);
            }
            // 挑的处理器得是有的（jobclasses.c 的 cores_far）
            if class == job::CORES && job::cores(&given).is_some_and(|mask| mask & !self.machine.affinity() != 0) {
                return Err(Status::INVALID_PARAMETER);
            }
            if class != job::PORT {
                let ignored = job.set(class, &given)?;
                if ignored != 0 {
                    // 照记，查得回来，但是不管：说一声
                    self.not_done("NtSetInformationJobObject", ignored, Some("这几个限额（只记着，不照着办）"));
                }
                return Ok(());
            }
            // JOBOBJECT_ASSOCIATE_COMPLETION_PORT：键、端口
            let (key, port) = match given.as_chunks::<8>() {
                ([key, port], []) => (u64::from_le_bytes(*key), i64::from_le_bytes(*port)),
                _ => return Err(Status::INFO_LENGTH_MISMATCH),
            };
            if port == 0 {
                return job.set_port(None);
            }
            match self.handles.get(port)?.object {
                Object::Completion(port) => job.set_port(Some((port, key))),
                _ => Err(Status::OBJECT_TYPE_MISMATCH),
            }
        };
        set().err().unwrap_or(Status::SUCCESS)
    }

    /// 开子进程时属性表里给的作业
    pub(super) fn jobs_given(&self, list: u64) -> Result<Vec<Arc<Held<H::Process>>>, Status> {
        let Some([_, size, at, _]) = self.attributes(list).into_iter().find(|item| item[0] == ATTRIBUTE_JOB_LIST)
        else {
            return Ok(Vec::new());
        };
        let mut bytes = vec![0u8; (size as usize).min(1 << 12) & !7];
        if !self.memory.read(at, &mut bytes) {
            return Err(Status::ACCESS_VIOLATION);
        }
        let handles = bytes.as_chunks::<8>().0.iter().map(|c| i64::from_le_bytes(*c));
        handles
            .map(|handle| match self.handles.get(handle)? {
                Opened { object: Object::Job(_), access } if access & job::JOB_OBJECT_ASSIGN_PROCESS == 0 => {
                    Err(Status::ACCESS_DENIED)
                }
                Opened { object: Object::Job(held), .. } => Ok(held),
                _ => Err(Status::OBJECT_TYPE_MISMATCH),
            })
            .collect()
    }
}
