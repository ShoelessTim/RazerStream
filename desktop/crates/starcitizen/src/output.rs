//! Sends key presses to the operating system. Only Windows can reach the
//! game; elsewhere presses are printed, which is enough for trying a layout.

use crate::engine::Output;
use crate::keys::Code;
use std::time::Duration;

pub struct System;

#[cfg(windows)]
impl Output for System {
    fn key(&mut self, code: Code, down: bool) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
        let up = if down { 0 } else { KEYEVENTF_KEYUP };
        let ki = match code {
            Code::Scan { code, extended } => KEYBDINPUT {
                wVk: 0,
                wScan: code,
                dwFlags: KEYEVENTF_SCANCODE | up | if extended { KEYEVENTF_EXTENDEDKEY } else { 0 },
                time: 0,
                dwExtraInfo: 0,
            },
            Code::Virtual(vk) => KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: up, time: 0, dwExtraInfo: 0 },
        };
        send(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } });
    }

    fn wheel(&mut self, clicks: i32) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
        let mi = MOUSEINPUT {
            dx: 0,
            dy: 0,
            mouseData: (clicks * 120) as u32,
            dwFlags: MOUSEEVENTF_WHEEL,
            time: 0,
            dwExtraInfo: 0,
        };
        send(INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } });
    }

    fn app_volume(&mut self, app: &str, step: i32) {
        match crate::volume::change(app, step) {
            Ok(Some(_)) => {}
            Ok(None) => eprintln!("{app} has made no sound yet, so it has no volume to change"),
            Err(e) => eprintln!("{e}"),
        }
    }

    fn pause(&mut self, time: Duration) {
        std::thread::sleep(time);
    }

    fn focused(&mut self) -> String {
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW};
        // SAFETY: a plain query; the buffer is as long as the length given.
        unsafe {
            let window = GetForegroundWindow();
            let mut title = [0u16; 128];
            let len = GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32);
            String::from_utf16_lossy(&title[..len.max(0) as usize])
        }
    }
}

#[cfg(windows)]
fn send(input: windows_sys::Win32::UI::Input::KeyboardAndMouse::INPUT) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT};
    // SAFETY: one fully initialised INPUT, with its true size.
    let sent = unsafe { SendInput(1, &input, std::mem::size_of::<INPUT>() as i32) };
    if sent != 1 {
        eprintln!("Windows refused a key press (is the game running as administrator?)");
    }
}

#[cfg(not(windows))]
impl Output for System {
    fn key(&mut self, code: Code, down: bool) {
        println!("key {code:?} {}", if down { "down" } else { "up" });
    }
    fn wheel(&mut self, clicks: i32) {
        println!("wheel {clicks:+}");
    }
    fn app_volume(&mut self, app: &str, step: i32) {
        println!("{app} volume {step:+}");
    }
    fn pause(&mut self, time: Duration) {
        std::thread::sleep(time);
    }
}
