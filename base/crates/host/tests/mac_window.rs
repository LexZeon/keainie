//! 真的 Mac 窗口和给 DXMT 的窗口表（ADR 0238，接 ADR 0234、ADR 0237）。
//!
//! 这个文件自己当 main（Cargo.toml 里 `harness = false`）：Cocoa 的窗口要在 Mac 的主线程上建。
//! 照 DXMT v0.81 的 winemetal 取表的样子查（winemetal_unix.c:1671–1716，Codex T-265，LGPL，只当对接线索）。
//! 窗口不显示：测试不往屏幕上弹东西。

#[cfg(target_os = "macos")]
fn main() {
    use base_host::main_thread::hand_off;
    use std::convert::Infallible;

    let result: Result<Infallible, String> = hand_off(|| Err(check().err().unwrap_or_else(|| "做完了".into())));
    let said = result.unwrap_err();
    assert_eq!(said, "做完了", "{said}");
    println!("mac_window：全过");
}

/// 表的一项：DXMT 拿到的样子（第几项从 0 数）
#[cfg(target_os = "macos")]
fn entry(index: usize) -> usize {
    // 安全：名字以 0 结尾；表一直在（可执行文件里的 static）
    let table = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"macdrv_functions".as_ptr()) } as *const usize;
    assert!(!table.is_null());
    // 安全：表有 24 项；底座会在别的线程上填，按原子的读
    unsafe { std::ptr::read_volatile(table.add(index)) }
}

#[cfg(target_os = "macos")]
fn check() -> Result<(), String> {
    use base_host::{cocoa, macdrv, main_thread::on_main};
    use std::mem::transmute;
    use std::time::Instant;

    // DXMT 经 dlsym(RTLD_DEFAULT, "macdrv_functions") 找表：表要在可执行文件导出的符号里
    // 安全：名字以 0 结尾
    if unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"macdrv_functions".as_ptr()) }.is_null() {
        return Err("dlsym 找不到 macdrv_functions".into());
    }
    // 布局是 DXMT 和 Wine 的 Mac 驱动之间的约定：没认出 DXMT 是哪一版以前，表是空的（DXMT 见了空的就说建不了视图，不会拿错函数）
    if (0..24).any(|i| entry(i) != 0) {
        return Err("还没认出 DXMT 的版本就给了表".into());
    }
    if appkit_loaded() {
        return Err("还没要窗口就装了 AppKit".into());
    }
    // 认的是 winemetal.so 的 LC_UUID：对过的两版认得，别的不认得
    let official = uuid("C213E142-92EF-362A-AF54-A171CDC1A564");
    let keainie = uuid("56971066-4FE6-3A2D-B34C-31D283AABF61");
    if macdrv::recognised(&official).is_none() || macdrv::recognised(&keainie).is_none() {
        return Err("对过的 DXMT v0.81 没认出来".into());
    }
    if macdrv::recognised(&[0; 16]).is_some()
        || macdrv::recognised(&uuid("C213E142-92EF-362A-AF54-A171CDC1A565")).is_some()
    {
        return Err("没对过的认成了对过的".into());
    }
    macdrv::offer();
    // DXMT 用的五项（Wine 的表从 1 数第 2、3、7、8、9 项，偏移 8、16、48、56、64）有了，别的空着
    for i in 0..24 {
        let want = [1, 2, 6, 7, 8].contains(&i);
        if (entry(i) != 0) != want {
            return Err(format!("表的第 {i} 项（从 0 数）{}", if want { "空着" } else { "不该有" }));
        }
    }

    // 建一个窗口：客户区 320×240，左上角在 Windows 的屏幕坐标 (100, 120)
    let title: Vec<u16> = "三角形".encode_utf16().collect();
    let started = Instant::now();
    // 普通的重叠窗口（WS_OVERLAPPED、WS_CAPTION、WS_SYSMENU、WS_MINIMIZEBOX：有标题栏、关闭和最小化按钮，ADR 0276）
    let style = cocoa::style_mask(0x00CA_0000);
    let window =
        cocoa::Window::create(100, 120, 320, 240, (0, 0, 320, 240), &title, style).ok_or("建不了 Cocoa 窗口")?;
    let first = started.elapsed();
    if !appkit_loaded() {
        return Err("建了窗口却没装 AppKit".into());
    }
    if cocoa::is_visible(window.window()) {
        return Err("还没显示的窗口在屏幕上".into());
    }
    if cocoa::size(window.client()) != (320.0, 240.0) {
        return Err(format!("客户区视图是 {:?}，不是 320×240", cocoa::size(window.client())));
    }
    check_picture(&window)?;
    check_menu_row(&title, style)?;
    const HWND: u64 = 0x1_0020;
    let shared = window.clone();
    macdrv::serve(Box::new(move |hwnd| (u64::from(hwnd) == HWND).then(|| shared.clone())));

    type GetWinData = extern "C" fn(u64) -> *mut [u64; 4];
    type ReleaseWinData = extern "C" fn(*mut [u64; 4]);
    type CreateMetalView = extern "C" fn(u64, u64) -> u64;
    type GetMetalLayer = extern "C" fn(u64) -> u64;
    type ReleaseMetalView = extern "C" fn(u64);
    // 安全：这几项是底座填的，类型照 winemetal_unix.c:1673–1680
    let (get, release, create, layer_of, release_view) = unsafe {
        (
            transmute::<usize, GetWinData>(entry(1)),
            transmute::<usize, ReleaseWinData>(entry(2)),
            transmute::<usize, CreateMetalView>(entry(6)),
            transmute::<usize, GetMetalLayer>(entry(7)),
            transmute::<usize, ReleaseMetalView>(entry(8)),
        )
    };

    // 没有 Cocoa 窗口的（不认得的、子窗口）：给一份视图都空着的记录，不给空指针（DXMT 不查空指针就读第 4 项）
    let none = get(0x2_0022);
    if none.is_null() {
        return Err("不认得的窗口给了空指针".into());
    }
    // 安全：get 给的记录，还没还
    let [_, w, v, c] = unsafe { *none };
    if [w, v, c] != [0, 0, 0] {
        return Err(format!("不认得的窗口的记录不是空的：{w:#x} {v:#x} {c:#x}"));
    }
    if create(0, 0) != 0 {
        return Err("在空视图上建出了 Metal 视图".into());
    }
    release(none);
    release(std::ptr::null_mut());

    // 照 DXMT：借窗口记录，在客户区视图上建 Metal 子视图、取图层，再还记录
    // GitHub 的 Mac 虚拟机这种没有 Metal 设备的：查到借记录为止，说一声
    let Some(device) = metal_device() else {
        let data = get(HWND);
        // 安全：get 给的记录，还没还
        let [hwnd, cocoa_window, _, client] = unsafe { *data };
        release(data);
        if hwnd != HWND || cocoa_window != window.window() as u64 || client != window.client() as u64 || client == 0 {
            return Err(format!("记录不对：{hwnd:#x} {cocoa_window:#x} {client:#x}"));
        }
        println!("这台 Mac 没有 Metal 设备：建 Metal 视图那几步没查（头一回建窗口 {first:?}）");
        return Ok(());
    };
    let data = get(HWND);
    // 安全：get 给的记录，还没还
    let [hwnd, cocoa_window, cocoa_view, client] = unsafe { *data };
    if hwnd != HWND || cocoa_window != window.window() as u64 || client != window.client() as u64 || client == 0 {
        return Err(format!("记录不对：{hwnd:#x} {cocoa_window:#x} {client:#x}"));
    }
    // 第 3 项是 D3DMetal 兼容记录留空的旧视图位置（T-265），DXMT 不读
    if cocoa_view != 0 {
        return Err("记录的第 3 项不是空的".into());
    }
    let started = Instant::now();
    let view = create(client, device);
    let layer = if view != 0 { layer_of(view) } else { 0 };
    let made = started.elapsed();
    release(data);
    if view == 0 || layer == 0 {
        return Err(format!("没建出 Metal 视图或图层：{view:#x} {layer:#x}"));
    }
    // 子视图挂在客户区视图下面、铺满它；图层是 CAMetalLayer，设备是给的那个。还了记录以后照样能用（DXMT 拿着它画）
    let (parent, kind, same_device, size) = on_main(move || {
        (
            cocoa::superview(view as _) as u64,
            cocoa::is_kind_of(layer as _, c"CAMetalLayer"),
            cocoa::device_of(layer as _) as u64 == device,
            cocoa::size(view as _),
        )
    });
    if parent != client || !kind || !same_device || size != (320.0, 240.0) {
        return Err(format!(
            "Metal 视图不对：父视图 {parent:#x}（应该是 {client:#x}），是 CAMetalLayer {kind}，设备对 {same_device}，大小 {size:?}"
        ));
    }
    // 第 9 项拆掉子视图（还记录不拆）；画面的视图不在客户区视图下面（和它并排、在它底下，盖住菜单栏和客户区）
    release_view(view);
    let left = on_main(move || cocoa::subview_count(client as _));
    if left != 0 {
        return Err(format!("拆了 Metal 视图，客户区视图下还有 {left} 个子视图（应该一个不剩）"));
    }
    println!("头一回建窗口（连装 AppKit）{first:?}；借记录、建 Metal 视图、取图层 {made:?}");
    Ok(())
}

/// 画面上屏（ADR 0277）：交一张 320×240 的，主线程做成 CGImage 摆到画面图层上，读回来颜色对；再交一张换下它，
/// 第一张的缓冲交还回来。顺便量 1920×1080 的画面整块拷和只拷变过的一块各要多久（顾问的意见③）
#[cfg(target_os = "macos")]
/// 有菜单栏的窗口：Mac 内容区是菜单栏加客户区（320×260），客户区视图只占下面 320×240（Metal 视图挂在它上面），
/// 画面盖住整块，按客户区坐标读的像素往下挪菜单栏那么高
fn check_menu_row(title: &[u16], style: u64) -> Result<(), String> {
    use base_host::cocoa::{self, Picture};
    use std::time::{Duration, Instant};
    let window =
        cocoa::Window::create(100, 120, 320, 260, (0, 20, 320, 240), title, style).ok_or("建不了第二个窗口")?;
    if cocoa::size(window.client()) != (320.0, 240.0) {
        return Err(format!("有菜单栏的客户区视图是 {:?}，不是 320×240", cocoa::size(window.client())));
    }
    let mut pixels = vec![base_nt::paint::pixel(0x00ff_ffff); 320 * 260];
    pixels[27 * 320 + 5] = base_nt::paint::pixel(0x0012_3456);
    window.present(Picture { width: 320, height: 260, pixels, clear: false, done: Box::new(|_| {}) });
    let started = Instant::now();
    loop {
        match window.picture_pixel(5, 7) {
            Some((320, 260, 0x56_3412)) => break,
            _ if started.elapsed() > Duration::from_secs(5) => {
                return Err(format!("客户区 (5, 7) 没读到画面的 (5, 27)：{:?}", window.picture_pixel(5, 7)))
            }
            _ => std::thread::sleep(Duration::from_millis(1)),
        }
    }
    window.place(100, 120, 400, 300, (0, 20, 400, 280));
    let started = Instant::now();
    while cocoa::size(window.client()) != (400.0, 280.0) {
        if started.elapsed() > Duration::from_secs(5) {
            return Err(format!("挪过以后客户区视图是 {:?}，不是 400×280", cocoa::size(window.client())));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}

fn check_picture(window: &std::sync::Arc<base_host::cocoa::Window>) -> Result<(), String> {
    use base_host::cocoa::Picture;
    use base_nt::metrics::Rect;
    use base_nt::paint::{Fill, Frames, Surface};
    use std::time::{Duration, Instant};

    let (back, returned) = std::sync::mpsc::channel();
    let wait_for = |color: u32| -> Result<Duration, String> {
        let started = Instant::now();
        loop {
            match window.picture_pixel(5, 7) {
                Some((320, 240, pixel)) if pixel == color => return Ok(started.elapsed()),
                _ if started.elapsed() > Duration::from_secs(5) => {
                    return Err(format!("5 秒内画面没摆上去：{:?}", window.picture_pixel(5, 7)))
                }
                _ => std::thread::sleep(Duration::from_millis(1)),
            }
        }
    };
    let mut pixels = vec![base_nt::paint::pixel(0x0099_6633); 320 * 240];
    pixels[7 * 320 + 5] = base_nt::paint::pixel(0x0012_3456);
    let first_back = back.clone();
    window.present(Picture {
        width: 320,
        height: 240,
        pixels,
        clear: false,
        done: Box::new(move |p| {
            let _ = first_back.send(p.len());
        }),
    });
    // COLORREF 0x00BBGGRR 读回来是 0xRRGGBB
    let shown = wait_for(0x56_3412)?;
    let second_back = back.clone();
    let pixels = vec![base_nt::paint::pixel(0x0000_00ff); 320 * 240];
    window.present(Picture {
        width: 320,
        height: 240,
        pixels,
        clear: false,
        done: Box::new(move |p| {
            let _ = second_back.send(p.len());
        }),
    });
    wait_for(0xff_0000)?;
    match returned.recv_timeout(Duration::from_secs(5)) {
        Ok(n) if n == 320 * 240 => {}
        other => return Err(format!("换下来的画面没交还：{other:?}")),
    }

    // 1080p：整块拷、只拷变过的 200×100
    let mut surface = Surface::new(1920, 1080);
    let mut frames = Frames::default();
    let give = frames.giver();
    let rounds = 30;
    let (mut full, mut dirty) = (Vec::new(), Vec::new());
    for i in 0..rounds {
        surface.fill(Rect { left: 0, top: 0, right: 1920, bottom: 1080 }, Fill::Color(i));
        let all = surface.take_dirty().unwrap();
        let mut fresh = Frames::default();
        let started = Instant::now();
        let frame = fresh.next(&surface, all);
        full.push(started.elapsed());
        drop(frame);
        // 来回两块：上一块交还了，这一块只补变过的
        let first = frames.next(&surface, all);
        give(first.generation, first.pixels);
        surface.fill(Rect { left: 100, top: 100, right: 300, bottom: 200 }, Fill::Color(i + 1));
        let small = surface.take_dirty().unwrap();
        let started = Instant::now();
        let frame = frames.next(&surface, small);
        dirty.push(started.elapsed());
        if frame.copied != 200 * 100 {
            return Err(format!("只该拷 20000 个像素，拷了 {}", frame.copied));
        }
        give(frame.generation, frame.pixels);
    }
    full.sort();
    dirty.sort();
    println!(
        "画面上屏：头一张摆上去 {shown:?}；1080p 整块拷中位 {:?}、只拷 200×100 中位 {:?}（各 {rounds} 次）",
        full[rounds as usize / 2],
        dirty[rounds as usize / 2]
    );
    Ok(())
}

/// AppKit 装进来了没有（只问，不装）
#[cfg(target_os = "macos")]
fn appkit_loaded() -> bool {
    let path = c"/System/Library/Frameworks/AppKit.framework/AppKit";
    // 安全：路径是 0 结尾的；RTLD_NOLOAD 只问不装
    !unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_NOLOAD | libc::RTLD_LAZY) }.is_null()
}

/// 系统默认的 Metal 设备（DXMT 自己建设备，这里替它建一个）
#[cfg(target_os = "macos")]
fn metal_device() -> Option<u64> {
    let path = c"/System/Library/Frameworks/Metal.framework/Metal";
    // 安全：路径、名字以 0 结尾；MTLCreateSystemDefaultDevice 是 Metal 公开的 C 函数
    unsafe {
        let metal = libc::dlopen(path.as_ptr(), libc::RTLD_NOW);
        let create = libc::dlsym(metal, c"MTLCreateSystemDefaultDevice".as_ptr());
        if create.is_null() {
            return None;
        }
        let create: extern "C" fn() -> u64 = std::mem::transmute(create);
        Some(create()).filter(|device| *device != 0)
    }
}

/// "C213E142-92EF-…" 这种写法的 UUID
#[cfg(target_os = "macos")]
fn uuid(text: &str) -> [u8; 16] {
    let hex: String = text.chars().filter(|c| *c != '-').collect();
    let mut out = [0u8; 16];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap();
    }
    out
}

#[cfg(not(target_os = "macos"))]
fn main() {}
