//! 读取系统的「最后一次操作」和锁屏状态，供离开检测用（#81）。
//! 只读距离上次操作多久，不读按键内容。其他平台暂不检测。

/// 最后一次键鼠操作的时刻（UTC 毫秒）；读不到或当前平台不支持时为 `None`
#[cfg(windows)]
pub fn last_input_at(now_ms: i64) -> Option<i64> {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY：只读取系统计数。两个计数都是开机以来的 32 位毫秒数，约 49.7 天回绕一次，用回绕减法求差
    unsafe {
        GetLastInputInfo(&mut info)
            .as_bool()
            .then(|| now_ms - i64::from(GetTickCount().wrapping_sub(info.dwTime)))
    }
}

#[cfg(not(windows))]
pub fn last_input_at(_now_ms: i64) -> Option<i64> {
    None
}

/// 是否锁屏（或停在登录界面）：这时接收输入的桌面不是用户的桌面，切换不过去
#[cfg(windows)]
pub fn locked() -> bool {
    use windows::Win32::System::StationsAndDesktops::{
        CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_SWITCHDESKTOP, OpenInputDesktop, SwitchDesktop,
    };

    // SAFETY：打开接收输入的桌面，试着切过去（就是当前桌面，不会有变化），然后关掉
    unsafe {
        match OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_SWITCHDESKTOP) {
            Ok(desktop) => {
                let locked = SwitchDesktop(desktop).is_err();
                let _ = CloseDesktop(desktop);
                locked
            }
            Err(_) => true,
        }
    }
}

#[cfg(not(windows))]
pub fn locked() -> bool {
    false
}
