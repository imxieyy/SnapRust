//! Clipboard tests confined to a private noninteractive window station.
//! A separate desktop alone would still share the user's clipboard.
use super::{bitmap, clipboard_version, copy_text, read_image, unicode_text};
use image::{Rgba, RgbaImage};
use snaprust_core::output::{Destination, Export, encode};
use std::{
    hash::{BuildHasher, RandomState},
    os::windows::process::CommandExt,
    process::{self, Command},
    ptr::{null, null_mut},
    sync::Arc,
};
use windows_sys::{
    Win32::{
        Foundation::{HANDLE, HWND},
        System::{
            DataExchange::{
                CloseClipboard, GetClipboardData, OpenClipboard, RegisterClipboardFormatW,
            },
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{CF_DIB, CF_UNICODETEXT},
            StationsAndDesktops::*,
            Threading::{CREATE_NO_WINDOW, GetCurrentThreadId},
        },
        UI::{
            Input::KeyboardAndMouse::{GetActiveWindow, SetActiveWindow},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

#[test]
#[ignore = "Starts a dedicated test process with its own noninteractive window station"]
fn private_station_round_trip() {
    const CHILD: &str = "SNAPRUST_PRIVATE_STATION_CHILD";
    const TEST: &str = "platform::windows::clipboard::isolated::private_station_round_trip";
    const PASS: &str = "private station round trip passed";
    if std::env::var_os(CHILD).is_none() {
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                TEST,
                "--ignored",
                "--test-threads=1",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "{}",
            String::from_utf8_lossy(&child.stderr)
        );
        assert!(String::from_utf8_lossy(&child.stdout).contains(PASS));
        return;
    }
    assert!(std::env::args().skip(1).eq([
        "--exact",
        TEST,
        "--ignored",
        "--test-threads=1",
        "--nocapture"
    ]));
    let owner = private_owner();
    exercise(owner);
    // SAFETY: Destroy our own noninteractive window on the creating thread.
    // Windows closes the assigned station and desktop when this child exits.
    // Never switch this process back to the original window station.
    assert_ne!(unsafe { DestroyWindow(owner) }, 0);
    println!("{PASS}");
}

fn private_owner() -> HWND {
    let random = RandomState::new().hash_one(process::id());
    let desktop_name = format!("SnapRust{random:016X}");
    let wide: Vec<u16> = desktop_name.encode_utf16().chain([0]).collect();
    let access = WINSTA_CREATEDESKTOP
        | WINSTA_READATTRIBUTES
        | WINSTA_ACCESSCLIPBOARD
        | WINSTA_ACCESSGLOBALATOMS
        | WINSTA_ENUMDESKTOPS;
    // SAFETY: Only the dedicated child changes its own station. Require a
    // fresh station, never open an existing one, and never call SwitchDesktop.
    // All pointers are local buffers or static strings for synchronous calls.
    unsafe {
        let original = object_name(GetProcessWindowStation());
        // A named station may require elevation. Try a system-generated
        // name on access denial. Never reuse an existing station.
        let mut station =
            CreateWindowStationW(wide.as_ptr(), CWF_CREATE_ONLY, access as u32, null());
        if station.is_null() && std::io::Error::last_os_error().raw_os_error() == Some(5) {
            station = CreateWindowStationW(null(), CWF_CREATE_ONLY, access as u32, null());
        }
        assert!(
            !station.is_null(),
            "CreateWindowStationW: {}",
            std::io::Error::last_os_error()
        );
        let station_name = object_name(station);
        assert!(!station_name.eq_ignore_ascii_case(&original));
        assert!(!station_name.eq_ignore_ascii_case("WinSta0"));
        assert_ne!(SetProcessWindowStation(station), 0);
        assert_eq!(object_name(GetProcessWindowStation()), station_name);
        let mut flags = USEROBJECTFLAGS::default();
        assert_ne!(
            GetUserObjectInformationW(
                GetProcessWindowStation(),
                UOI_FLAGS,
                (&raw mut flags).cast(),
                size_of::<USEROBJECTFLAGS>() as u32,
                null_mut()
            ),
            0
        );
        assert_eq!(flags.dwFlags & WSF_VISIBLE as u32, 0);

        let desktop = CreateDesktopW(
            wide.as_ptr(),
            null(),
            null(),
            0,
            DESKTOP_CREATEWINDOW | DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS,
            null(),
        );
        assert!(
            !desktop.is_null(),
            "CreateDesktopW: {}",
            std::io::Error::last_os_error()
        );
        assert_ne!(SetThreadDesktop(desktop), 0);
        let assigned = GetThreadDesktop(GetCurrentThreadId());
        assert_eq!(object_name(assigned), desktop_name);
        let mut input = 1i32;
        assert_ne!(
            GetUserObjectInformationW(
                assigned,
                UOI_IO,
                (&raw mut input).cast(),
                size_of::<i32>() as u32,
                null_mut()
            ),
            0
        );
        assert_eq!(input, 0);
        let window = CreateWindowExW(
            0,
            w!("STATIC"),
            null(),
            WS_POPUP,
            0,
            0,
            20,
            20,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        assert!(!window.is_null());
        ShowWindow(window, SW_SHOW);
        SetActiveWindow(window);
        assert_eq!(GetActiveWindow(), window);
        assert_eq!(object_name(GetProcessWindowStation()), station_name);
        assert_eq!(
            object_name(GetThreadDesktop(GetCurrentThreadId())),
            desktop_name
        );
        window
    }
}

fn object_name(object: HANDLE) -> String {
    assert!(!object.is_null());
    let mut actual = [0u16; 128];
    // SAFETY: Read only the name of a station or desktop held by this child.
    assert_ne!(
        unsafe {
            GetUserObjectInformationW(
                object,
                UOI_NAME,
                actual.as_mut_ptr().cast(),
                size_of_val(&actual) as u32,
                null_mut(),
            )
        },
        0
    );
    let end = actual.iter().position(|&ch| ch == 0).unwrap();
    assert_ne!(end, 0);
    String::from_utf16(&actual[..end]).unwrap()
}

fn exercise(owner: HWND) {
    let image = Arc::new(RgbaImage::from_fn(11, 7, |x, y| {
        Rgba([x as u8, 75, y as u8, 255])
    }));
    let version = clipboard_version();
    let Export::Clipboard { png, .. } = encode(&image, Destination::Clipboard { version }).unwrap()
    else {
        panic!("missing PNG")
    };
    let text = "合成数据\nSnapRust 📌";
    assert!(copy_text(text));
    let send = |version| {
        let super::Export::Clipboard(data) =
            super::encode(&image, Destination::Clipboard { version }).unwrap()
        else {
            panic!("missing payload")
        };
        data.send(owner)
    };
    assert!(!send(version));
    check_bytes(owner, CF_UNICODETEXT.into(), &unicode_text(text));
    assert!(read_image().is_err());
    assert!(send(clipboard_version()));
    // SAFETY: Static UTF-16 name, after verifying the private station.
    let format = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    check_bytes(owner, format, &png);
    let mut dib = vec![0; bitmap::size(&image).unwrap()];
    bitmap::write(&image, &mut dib);
    check_bytes(owner, CF_DIB.into(), &dib);
    assert!(read_image().unwrap() == image);

    // A broken preferred format must not mask a valid bitmap supplied by
    // the same clipboard owner. Exercise real format negotiation in user32.
    assert!(super::publish(
        owner,
        [
            (format, super::Payload::from_bytes(b"invalid PNG").unwrap()),
            (CF_DIB.into(), super::Payload::from_bytes(&dib).unwrap()),
        ],
        clipboard_version(),
    ));
    assert!(read_image().unwrap() == image);
}

fn check_bytes(owner: HWND, format: u32, expected: &[u8]) {
    // SAFETY: Only our generated data lives on this child's private station.
    // The borrowed pointer is compared while locked and before closing.
    unsafe {
        assert_ne!(OpenClipboard(owner), 0);
        let handle = GetClipboardData(format);
        assert!(!handle.is_null() && GlobalSize(handle) >= expected.len());
        let data = GlobalLock(handle);
        assert!(!data.is_null());
        let same = std::slice::from_raw_parts(data.cast::<u8>(), expected.len()) == expected;
        GlobalUnlock(handle);
        CloseClipboard();
        assert!(same);
    }
}
