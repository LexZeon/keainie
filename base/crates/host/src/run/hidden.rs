// SPDX-License-Identifier: LGPL-2.1-or-later
//! 真 Windows Server 2025，stdgui、stdinherit、conopen。这里从父进程给出的号测到子进程装好的表。
use super::*;
use base_nt::console::{End, ITS_CONSOLE};
use base_nt::file::{Kind, Stream, FILE_SYNCHRONOUS_IO_NONALERT};

fn child(startup: &base_nt::start::Startup, [input, output, error]: [Handle; 3]) -> Start<'_> {
    Start { image: "", directory: "", command_line: "", environment: &[], input, output, error, startup }
}

type Slip = Arc<crate::conpty::quiet::Quiet>;

// 一个 Mac 进程里只有一个控制台：几道题轮着来。条子要拿到问完，扔了就是 FreeConsole
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn fill(calls: &Calls<Mac, Current>, start: &mut Start, given: u64) -> Result<Slip, Error> {
    let console = console::at_start(console::SUBSYSTEM_CONSOLE, Some(given));
    reserve_standard(calls, start, console);
    let seed = || crate::conpty::quiet::Seed {
        start: Default::default(),
        pages: Box::new(|| Some((std::path::PathBuf::new(), 65001))),
        above: None,
        abandon: Arc::new(|| {}),
    };
    let slip = crate::conpty::quiet::promise(console, seed).ok_or(Error::Status(Status::ACCESS_DENIED))?;
    standard_handles(calls, start, None, console)?;
    Ok(slip)
}

#[test]
fn three_console_handles_without_a_window() -> Result<(), Error> {
    let _one = ONE.lock();
    let startup = Default::default();
    for given in [u64::from(-2i32 as u32), -2i64 as u64] {
        let calls = Calls::<Mac, Current>::new(Current, MacPages::without_low());
        let mut start = child(&startup, [ITS_CONSOLE as Handle; 3]);
        let _slip = fill(&calls, &mut start, given)?;
        for (handle, end) in [(start.input, End::Input), (start.output, End::Output), (start.error, End::Output)] {
            let lent = calls.handles.lend(handle).map_err(Error::Status)?;
            assert!(lent.flags.inherit);
            let Object::File(file) = lent.opened.object else { return Err(Error::Status(Status::INVALID_HANDLE)) };
            assert_eq!(file.kind(), Kind::Stream(Stream::Console(end)));
            assert_eq!(file.mode() & FILE_SYNCHRONOUS_IO_NONALERT, FILE_SYNCHRONOUS_IO_NONALERT);
            assert_eq!(lent.opened.access & 3, 3);
        }
    }
    Ok(())
}

// stdgui 的「没有、不能继承的文件、文件 开命令行程序，说了，看不见的控制台又继承」。
#[test]
fn filling_input_does_not_turn_a_bad_output_into_a_console() -> Result<(), Error> {
    let _one = ONE.lock();
    let calls = Calls::<Mac, Current>::new(Current, MacPages::without_low());
    let mut startup = base_nt::start::Startup::default();
    startup.numbers[7] = 0x100;
    let mut start = child(&startup, [ITS_CONSOLE as Handle, 4, 8]);
    let path = std::env::temp_dir().join(format!("stdgui-{}", std::process::id()));
    let target = std::fs::File::create_new(&path).map_err(Error::Memory)?;
    std::fs::remove_file(path).map_err(Error::Memory)?;
    let file = Arc::new(files::wrap(target.into(), true).map_err(Error::Memory)?);
    let opened = Opened { object: Object::File(file.clone()), access: 2 };
    let flags = HandleFlags { inherit: true, protect: false };
    calls.handles.insert_at(8, Lent { opened, flags, name: None }).map_err(Error::Status)?;
    let _slip = fill(&calls, &mut start, -2i64 as u64)?;
    assert_eq!((start.output, start.error), (4, 8));
    assert!(matches!(calls.handles.get(4), Err(Status::INVALID_HANDLE)));
    let error = calls.handles.get(8).map_err(Error::Status)?;
    assert!(matches!(error.object, Object::File(f) if Arc::ptr_eq(&f, &file)));
    assert!(calls.handles.get(start.input).is_ok());
    Ok(())
}

// coninherit「无窗口」的标准出能问模式、查屏幕和写字，conquiet 的写了读得回来、FreeConsole 以后旧句柄答 6。
#[test]
fn hidden_control_requests_without_a_terminal() -> Result<(), Error> {
    let _one = ONE.lock();
    let calls = Calls::<Mac, Current>::new(Current, MacPages::without_low());
    let startup = Default::default();
    let mut start = child(&startup, [ITS_CONSOLE as Handle; 3]);
    let slip = fill(&calls, &mut start, -2i64 as u64)?;
    let control =
        Calls::<Mac, Current>::named("NtDeviceIoControlFile").ok_or(Error::Status(Status::NOT_IMPLEMENTED))?;
    let ask = |h: Handle, code: u32, bytes: &[u8], answer: &mut [u8]| {
        let mut result = [0u64; 2];
        let args = [
            h as u64,
            0,
            0,
            0,
            result.as_mut_ptr() as u64,
            u64::from(code),
            bytes.as_ptr() as u64,
            bytes.len() as u64,
            answer.as_mut_ptr() as u64,
            answer.len() as u64,
        ];
        // 安全：十个参数和读写缓冲都活到调用结束。
        let status = control(&calls, &unsafe { crate::calls::Arguments::new(args.as_ptr()) });
        (status, result[1])
    };
    for h in [start.input, start.output, start.error] {
        assert_eq!(ask(h, console::GET_MODE, &[], &mut [0; 4]), (Status::SUCCESS, 4));
        let mut screen = [0; console::OUTPUT_INFO_SIZE];
        let info = ask(h, console::GET_OUTPUT_INFO, &[], &mut screen);
        if h == start.input {
            // 哪个错误都行，kernelbase 都换成 6
            assert_ne!(info.0, Status::SUCCESS);
        } else {
            assert_eq!(info, (Status::SUCCESS, screen.len() as u64));
            assert_eq!(ask(h, console::WRITE_CONSOLE, &[b'x', 0], &mut []), (Status::SUCCESS, 0));
        }
    }
    let (from, mut cells) = ([[0; 4], [0; 4], [0; 4], 1u32.to_le_bytes()], [0; 4]);
    assert_eq!(ask(start.output, console::READ_OUTPUT, from.as_flattened(), &mut cells), (Status::SUCCESS, 4));
    assert_eq!(cells, [b'x', 0, b'x', 0]);
    drop(slip);
    for h in [start.input, start.output, start.error] {
        assert_eq!(ask(h, console::GET_MODE, &[], &mut [0; 4]).0, Status::INVALID_HANDLE);
    }
    Ok(())
}
