// SPDX-License-Identifier: LGPL-2.1-or-later
//! 微软 WM_TIMECHANGE、SetWaitableTimer、PBT_APMPOWERSTATUSCHANGE。Mac 的通知从第一扇窗口起订阅，
//! 只在变化时重新问，取消息、读钟和查电量都不用顺路检查。
use super::*;
use crate::battery::Battery;
use crate::mac_input::{deliver, MacInput};

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    #[cfg(any(target_arch = "x86_64", test))]
    pub(crate) fn clock_changed(&self) {
        // 绝对到期时间跟系统时钟。让已经睡下的等待者重看一次，早拨、晚拨都不用改相对间隔。
        wait::changed();
        for hwnd in self.to_everyone() {
            self.notify_later(hwnd, 0x1e, 0, 0);
        }
    }
}

// 苹果 IOPowerSources 连估计的剩余分钟变了也会通知。底座只把供电、充电和电量的变化转给程序。
// 第一份只记住，不算发生了变化。10 是 PBT_APMPOWERSTATUSCHANGE。
fn power_change(previous: &mut Option<Battery>, battery: Battery) -> Option<MacInput> {
    let old = previous.replace(battery)?;
    let status = |b: Battery| (b.plugged, b.charging, b.percent);
    (status(old) != status(battery)).then_some(MacInput::Power(10))
}

extern "C" fn power() {
    use std::sync::{Mutex, PoisonError};
    static PREVIOUS: Mutex<Option<Battery>> = Mutex::new(None);
    let Some(battery) = crate::battery::sample() else { return };
    let input = power_change(&mut PREVIOUS.lock().unwrap_or_else(PoisonError::into_inner), battery);
    if let Some(input) = input {
        deliver(input);
    }
}

extern "C" fn clock() {
    #[cfg(target_arch = "x86_64")]
    crate::run::clock_changed();
}

pub(crate) fn watch() {
    unsafe extern "C" {
        fn keainie_watch_changes(clock: extern "C" fn(), power: extern "C" fn());
    }
    // 安全：两个函数始终有效。只在创建窗口的主线程安装，回调在单独的串行队列上。
    unsafe { keainie_watch_changes(clock, power) }
}

#[cfg(test)]
mod tests {
    use super::super::objects::tests::{Alone, TestHost};
    use super::*;
    use base_nt::queue::Event;

    // 微软 WM_TIMECHANGE、SetWaitableTimer 和 broadcast.c：隐藏顶层也收，子窗口和只收消息的窗口不收。
    #[test]
    fn clock_change_reaches_top_level_windows() -> Result<(), &'static str> {
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let generation = wait::generation();
        calls.clock_changed();
        assert_ne!(generation, wait::generation());
        calls.with_own_queue(|_| ());
        let add = |parent, message| {
            calls
                .windows
                .add(base_nt::window::Window {
                    desktop: calls.desktop_id(),
                    thread: Calls::<TestHost, Alone>::thread_id(),
                    parent,
                    message,
                    ..Default::default()
                })
                .ok_or("没建成窗口")
        };
        let first = add(0, false)?;
        let second = add(0, false)?;
        add(first, false)?;
        add(0, true)?;
        calls.clock_changed();
        let mut received = vec![];
        while let Some(event) = calls.with_own_queue(|q| q.pop_event(None)) {
            let Event::Sent(letter) = event else { return Err("不是发来的消息") };
            assert_eq!((letter.message, letter.wparam, letter.lparam), (0x1e, 0, 0));
            received.push(letter.hwnd);
        }
        received.sort_unstable();
        assert_eq!(received, [first, second]);
        Ok(())
    }

    // 微软 PBT_APMPOWERSTATUSCHANGE：电源或电量变了，程序再问 GetSystemPowerStatus。
    #[test]
    fn power_changes_reach_the_window_once() -> Result<(), &'static str> {
        let calls = Arc::new(Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low()));
        calls.with_own_queue(|_| ());
        let top = calls
            .windows
            .add(base_nt::window::Window {
                desktop: calls.desktop_id(),
                thread: Calls::<TestHost, Alone>::thread_id(),
                ..Default::default()
            })
            .ok_or("没建成窗口")?;
        let mut previous = None;
        for (ac, charge, percent, minutes, expected) in [
            (true, true, 20, None, false),
            (false, false, 20, Some(40), true),
            (false, false, 20, Some(39), false),
            (false, false, 19, Some(38), true),
            (true, false, 19, None, true),
            (true, true, 19, None, true),
        ] {
            let battery = Battery { plugged: ac, charging: charge, percent: Some(percent), minutes };
            if let Some(input) = power_change(&mut previous, battery) {
                calls.mac_input(input);
            }
            let event = || calls.with_own_queue(|q| q.pop_event(None));
            if expected {
                let Some(Event::Sent(letter)) = event() else { return Err("没收到电源消息") };
                assert_eq!((letter.hwnd, letter.message, letter.wparam, letter.lparam), (top, 0x218, 10, 0));
            }
            assert!(event().is_none());
        }
        Ok(())
    }
}

#[test]
#[ignore = "只在比较前后时跑"]
fn daily_cost() {
    use super::objects::tests::{Alone, TestHost};
    use std::hint::black_box;
    let calls = Arc::new(Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low()));
    calls.with_own_queue(|_| ());
    fn measure(name: &str, n: u128, mut work: impl FnMut()) {
        let mut samples = [0; 9];
        for sample in &mut samples {
            let start = std::time::Instant::now();
            for _ in 0..n {
                work();
            }
            *sample = start.elapsed().as_nanos() / n;
        }
        samples.sort_unstable();
        println!("{name}（纳秒）{samples:?}");
    }
    measure("读钟", 500_000, || {
        black_box(now());
    });
    measure("读区域", 500_000, || {
        black_box(crate::nls::default_locale(true));
    });
    measure("空队列", 100_000, || {
        black_box(calls.with_own_queue(|q| q.pop_event(None)));
    });
    let facts = base_nt::electric::Facts { percent: Some(20), ..Default::default() };
    measure("填电池状态", 100_000, || {
        let _ = black_box(base_nt::electric::answer(base_nt::electric::BATTERY, black_box(&facts)));
    });
}
