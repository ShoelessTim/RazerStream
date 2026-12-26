//! One app's volume, as in the Windows volume mixer. Apps are found by the
//! name in their sound session, because Windows hides the game's file path
//! from other programs.

/// The program's file name inside a Windows session identifier, such as
/// `{device}|\Device\HarddiskVolume3\Games\StarCitizen.exe%b{guid}`.
pub fn session_exe(identifier: &str) -> Option<&str> {
    let path = identifier.split_once('|')?.1.split("%b").next()?;
    let name = path.rsplit('\\').next()?;
    (!name.is_empty() && name != "#").then_some(name)
}

/// A volume from 0 to 1, moved by `step` percent and kept in range.
pub fn stepped(volume: f32, step: i32) -> f32 {
    // Whole percents, so repeated turns do not drift.
    (((volume * 100.0).round() as i32).saturating_add(step)).clamp(0, 100) as f32 / 100.0
}

/// An app with a sound session, and its volume from 0 to 1.
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub app: String,
    pub volume: f32,
}

/// Every volume a dial can show.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mix {
    /// The whole PC's volume from 0 to 1, and whether it is muted.
    pub master: Option<(f32, bool)>,
    pub apps: Vec<Session>,
}

/// Reads them all; whatever cannot be read is left out.
pub fn mix() -> Mix {
    Mix { master: master().ok(), apps: sessions().unwrap_or_default() }
}

#[cfg(not(windows))]
pub fn master() -> Result<(f32, bool), String> {
    Err("the volume reading needs Windows".to_owned())
}

#[cfg(not(windows))]
pub fn sessions() -> Result<Vec<Session>, String> {
    Err("per-app volume needs Windows".to_owned())
}

#[cfg(not(windows))]
pub fn change(_app: &str, _step: i32) -> Result<Option<f32>, String> {
    Err("per-app volume needs Windows".to_owned())
}

#[cfg(windows)]
pub use windows::{change, master, sessions};

#[cfg(windows)]
mod windows {
    use super::{session_exe, stepped, Session};
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};
    use windows_sys::core::{GUID, HRESULT};
    use windows_sys::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
    };

    const DEVICE_ENUMERATOR: GUID = GUID::from_u128(0xBCDE0395_E52F_467C_8E3D_C4579291692E);
    const I_DEVICE_ENUMERATOR: GUID = GUID::from_u128(0xA95664D2_9614_4F35_A746_DE8DB63617E6);
    const I_SESSION_MANAGER2: GUID = GUID::from_u128(0x77AA99A0_1BD6_484F_8BC7_2C654C9A9B6F);
    const I_SESSION_CONTROL2: GUID = GUID::from_u128(0xBFB7FF88_7239_4FC9_8FA2_07C950BE9C6D);
    const I_SIMPLE_VOLUME: GUID = GUID::from_u128(0x87CE5498_68D6_44E5_9215_6DA47EF883D8);

    const I_ENDPOINT_VOLUME: GUID = GUID::from_u128(0x5CDF2C82_841E_4546_9722_0CF74078229A);

    const PLAYBACK: i32 = 0; // eRender
    const EVERYDAY: i32 = 0; // eConsole
    const ACTIVE: u32 = 1; // DEVICE_STATE_ACTIVE

    type Raw = *mut c_void;

    /// A COM object, released when dropped. windows-sys has no COM methods,
    /// so they are called by their place in the interface's method table.
    struct Com(Raw);

    impl Drop for Com {
        fn drop(&mut self) {
            // SAFETY: slot 2 of every COM interface is Release.
            unsafe {
                let release: unsafe extern "system" fn(Raw) -> u32 = self.method(2);
                release(self.0);
            }
        }
    }

    impl Com {
        /// SAFETY: `F` must be the true signature of the method in `slot`.
        unsafe fn method<F: Copy>(&self, slot: usize) -> F {
            let table = *(self.0 as *const *const *const c_void);
            std::mem::transmute_copy(&*table.add(slot))
        }

        fn cast(&self, id: &GUID) -> Result<Com, String> {
            made("QueryInterface", |out| unsafe {
                let query: unsafe extern "system" fn(Raw, *const GUID, *mut Raw) -> HRESULT = self.method(0);
                query(self.0, id, out)
            })
        }

        /// Calls a method that takes nothing and hands back an object.
        /// SAFETY: the method in `slot` must have that shape.
        unsafe fn get(&self, slot: usize, what: &str) -> Result<Com, String> {
            let f: unsafe extern "system" fn(Raw, *mut Raw) -> HRESULT = self.method(slot);
            made(what, |out| f(self.0, out))
        }

        /// SAFETY: as `get`, for a method that takes an index.
        unsafe fn item<I: Copy>(&self, slot: usize, index: I, what: &str) -> Result<Com, String> {
            let f: unsafe extern "system" fn(Raw, I, *mut Raw) -> HRESULT = self.method(slot);
            made(what, |out| f(self.0, index, out))
        }
    }

    fn check(what: &str, result: HRESULT) -> Result<(), String> {
        if result < 0 {
            return Err(format!("Windows sound: {what} failed ({result:#010X})"));
        }
        Ok(())
    }

    fn made(what: &str, call: impl FnOnce(*mut Raw) -> HRESULT) -> Result<Com, String> {
        let mut raw = null_mut();
        check(what, call(&mut raw))?;
        if raw.is_null() {
            return Err(format!("Windows sound: {what} gave nothing"));
        }
        Ok(Com(raw))
    }

    fn device_list() -> Result<Com, String> {
        // SAFETY: the pointers are valid and `made` checks the result.
        unsafe {
            // Fails harmlessly if this thread already chose another mode.
            CoInitializeEx(null(), COINIT_MULTITHREADED as u32);
            made("opening the device list", |out| {
                CoCreateInstance(&DEVICE_ENUMERATOR, null_mut(), CLSCTX_ALL, &I_DEVICE_ENUMERATOR, out)
            })
        }
    }

    /// Asks a device for one of its services.
    fn activate(device: &Com, id: &GUID) -> Result<Com, String> {
        // SAFETY: slot 3 of IMMDevice is Activate.
        unsafe {
            let f: unsafe extern "system" fn(Raw, *const GUID, u32, *const c_void, *mut Raw) -> HRESULT =
                device.method(3);
            made("opening the mixer", |out| f(device.0, id, CLSCTX_ALL, null(), out))
        }
    }

    /// The volume of the PC's default speakers, and whether they are muted.
    pub fn master() -> Result<(f32, bool), String> {
        let devices = device_list()?;
        // SAFETY: slots and signatures follow mmdeviceapi.h and endpointvolume.h.
        unsafe {
            let speakers = made("finding the speakers", |out| {
                let f: unsafe extern "system" fn(Raw, i32, i32, *mut Raw) -> HRESULT = devices.method(4);
                f(devices.0, PLAYBACK, EVERYDAY, out)
            })?;
            let volume = activate(&speakers, &I_ENDPOINT_VOLUME)?;
            let (mut level, mut muted) = (0f32, 0i32);
            let f: unsafe extern "system" fn(Raw, *mut f32) -> HRESULT = volume.method(9);
            check("reading the volume", f(volume.0, &mut level))?;
            let f: unsafe extern "system" fn(Raw, *mut i32) -> HRESULT = volume.method(15);
            check("reading mute", f(volume.0, &mut muted))?;
            Ok((level, muted != 0))
        }
    }

    /// Runs `each` on every named playback session on every active device.
    fn visit(mut each: impl FnMut(&str, &Com) -> Result<(), String>) -> Result<(), String> {
        let devices = device_list()?;
        // SAFETY: slots and signatures follow mmdeviceapi.h and audiopolicy.h.
        unsafe {
            let list = made("listing devices", |out| {
                let f: unsafe extern "system" fn(Raw, i32, u32, *mut Raw) -> HRESULT = devices.method(3);
                f(devices.0, PLAYBACK, ACTIVE, out)
            })?;
            let mut count = 0u32;
            let f: unsafe extern "system" fn(Raw, *mut u32) -> HRESULT = list.method(3);
            check("counting devices", f(list.0, &mut count))?;
            for i in 0..count {
                // A device can vanish while we look; skip it.
                let Ok(device) = list.item(4, i, "opening a device") else { continue };
                let Ok(manager) = activate(&device, &I_SESSION_MANAGER2) else { continue };
                let sessions = manager.get(5, "listing sessions")?;
                let mut count = 0i32;
                let f: unsafe extern "system" fn(Raw, *mut i32) -> HRESULT = sessions.method(3);
                check("counting sessions", f(sessions.0, &mut count))?;
                for n in 0..count {
                    let Ok(session) = sessions.item(4, n, "opening a session") else { continue };
                    let Ok(control) = session.cast(&I_SESSION_CONTROL2) else { continue };
                    let Some(id) = identifier(&control) else { continue };
                    let Some(app) = session_exe(&id) else { continue };
                    each(app, &session.cast(&I_SIMPLE_VOLUME)?)?;
                }
            }
        }
        Ok(())
    }

    /// SAFETY: `control` must be an IAudioSessionControl2.
    unsafe fn identifier(control: &Com) -> Option<String> {
        let mut text: *mut u16 = null_mut();
        let f: unsafe extern "system" fn(Raw, *mut *mut u16) -> HRESULT = control.method(12);
        if f(control.0, &mut text) < 0 || text.is_null() {
            return None;
        }
        let length = (0..).take_while(|&i| *text.add(i) != 0).count();
        let id = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        CoTaskMemFree(text as *const c_void);
        Some(id)
    }

    fn read(volume: &Com) -> Result<f32, String> {
        let mut level = 0f32;
        // SAFETY: slot 4 of ISimpleAudioVolume is GetMasterVolume.
        unsafe {
            let f: unsafe extern "system" fn(Raw, *mut f32) -> HRESULT = volume.method(4);
            check("reading a volume", f(volume.0, &mut level))?;
        }
        Ok(level)
    }

    fn write(volume: &Com, level: f32) -> Result<(), String> {
        // SAFETY: slot 3 of ISimpleAudioVolume is SetMasterVolume; the event
        // context may be null.
        unsafe {
            let f: unsafe extern "system" fn(Raw, f32, *const GUID) -> HRESULT = volume.method(3);
            check("setting a volume", f(volume.0, level, null()))
        }
    }

    /// Every app the volume mixer can show.
    pub fn sessions() -> Result<Vec<Session>, String> {
        let mut found = vec![];
        visit(|app, volume| {
            found.push(Session { app: app.to_owned(), volume: read(volume)? });
            Ok(())
        })?;
        Ok(found)
    }

    /// Moves every session of `app` by `step` percent and returns the new
    /// volume, or None when the app has made no sound yet.
    pub fn change(app: &str, step: i32) -> Result<Option<f32>, String> {
        let mut now = None;
        visit(|name, volume| {
            if name.eq_ignore_ascii_case(app) {
                let level = stepped(read(volume)?, step);
                write(volume, level)?;
                now = Some(level);
            }
            Ok(())
        })?;
        Ok(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_program_in_a_session_name() {
        let game = r"{0.0.0.00000000}.{ab}|\Device\HarddiskVolume3\Games\LIVE\Bin64\StarCitizen.exe%b{00000000-0000-0000-0000-000000000000}";
        assert_eq!(session_exe(game), Some("StarCitizen.exe"));
        // System sounds and driver sessions have no program.
        assert_eq!(session_exe("{0.0.0.00000000}.{ab}|#%b{A9EF3FD9-4240-455E-A4D5-F2B3301887B2}"), None);
        assert_eq!(session_exe("nonsense"), None);
    }

    #[test]
    fn steps_stay_in_range_and_do_not_drift() {
        assert_eq!(stepped(0.5, 2), 0.52);
        assert_eq!(stepped(0.99, 6), 1.0);
        assert_eq!(stepped(0.01, -6), 0.0);
        let mut v = 0.4;
        for _ in 0..20 {
            v = stepped(v, 2);
        }
        for _ in 0..20 {
            v = stepped(v, -2);
        }
        assert_eq!(v, 0.4);
    }

    /// Runs the real calls; a build machine may have no sound device.
    #[cfg(windows)]
    #[test]
    fn an_absent_app_changes_nothing() {
        match change("no-such-program.exe", 2) {
            Ok(found) => assert_eq!(found, None),
            Err(e) => println!("no sound on this machine: {e}"),
        }
    }
}
