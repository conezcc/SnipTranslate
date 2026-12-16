use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use sniptranslate_core::geometry::Rect;
use sniptranslate_core::pixels::Pixels;
use sniptranslate_core::snipaste;

use crate::platform::SnipEvent;
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE, STILL_ACTIVE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};

pub const ID: &str = "snipaste";
/// What to enter as a custom command in Snipaste. Snipaste expands the variable, so the command is the same on every
/// machine, and `silent` keeps it from announcing each save with a notification.
pub const COMMAND: &str = "snip -o %TEMP%\\SnipTranslate.png;silent";
const LOG_TAIL_BYTES: u64 = 16 * 1024;

fn snip_file() -> PathBuf {
    std::env::var_os("TEMP")
        .map_or_else(std::env::temp_dir, PathBuf::from)
        .join("SnipTranslate.png")
}

/// Takes each picture Snipaste saves to the snip file, as soon as Snipaste has written it, and looks up where it was
/// taken in splog.txt next to the running Snipaste executable, so the pin shows exactly what was selected, where it
/// was selected. Snipaste itself is only read from, never touched. Watching stops when the watcher is dropped.
pub fn watch(report: impl Fn(SnipEvent) + Send + 'static) -> notify::Result<RecommendedWatcher> {
    let file = snip_file();
    let target = file.clone();
    let mut snipaste: Option<Snipaste> = None;
    let mut save: Option<Save> = None;
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let Ok(event) = event else {
            return;
        };
        let created = matches!(event.kind, EventKind::Create(_));
        if !created && !matches!(event.kind, EventKind::Modify(_))
            || !event.paths.iter().any(|p| p == &target)
        {
            return;
        }
        if created || save.is_none() {
            if !snipaste.as_ref().is_some_and(Snipaste::is_running) {
                snipaste = Snipaste::find();
            }
            save = snipaste.as_ref().and_then(|s| Save::begin(s, &target));
            if let Some(rect) = save.as_mut().and_then(|s| s.rect(&target)) {
                report(SnipEvent::Taken(rect));
            }
        }
        // A picture that does not decode or cannot be removed is still being written; the last notification comes when
        // Snipaste closes the file.
        let Some(image) = save.as_mut().and_then(Save::picture) else {
            return;
        };
        if std::fs::remove_file(&target).is_err() {
            return;
        }
        if let Some(rect) = save.take().and_then(|mut s| s.rect(&target)) {
            report(SnipEvent::Saved(rect, image));
        }
    })?;
    if let Some(directory) = file.parent() {
        watcher.watch(directory, RecursiveMode::NonRecursive)?;
    }
    Ok(watcher)
}

/// The files of a screenshot that Snipaste is saving, open from the moment it starts: a file that was just written is
/// slow to open.
struct Save {
    picture: File,
    log: File,
}

impl Save {
    fn begin(snipaste: &Snipaste, file: &Path) -> Option<Save> {
        Some(Save {
            picture: File::open(file).ok()?,
            log: File::open(snipaste.directory.join("splog.txt")).ok()?,
        })
    }

    fn rect(&mut self, file: &Path) -> Option<Rect> {
        let length = self.log.metadata().ok()?.len();
        self.log
            .seek(SeekFrom::Start(length.saturating_sub(LOG_TAIL_BYTES)))
            .ok()?;
        let mut tail = Vec::new();
        self.log.read_to_end(&mut tail).ok()?;
        snipaste::last_snip(&String::from_utf8_lossy(&tail), &file.to_string_lossy())
    }

    fn picture(&mut self) -> Option<Pixels> {
        let mut encoded = Vec::new();
        self.picture.rewind().ok()?;
        self.picture.read_to_end(&mut encoded).ok()?;
        Pixels::decode(&encoded).ok()
    }
}

/// The running Snipaste, remembered between snips because finding it takes a while.
struct Snipaste {
    process: OwnedHandle,
    directory: PathBuf,
}

impl Snipaste {
    fn find() -> Option<Snipaste> {
        let mut found = None;
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot == INVALID_HANDLE_VALUE {
                return None;
            }
            let mut entry = PROCESSENTRY32W {
                dwSize: size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut more = Process32FirstW(snapshot, &mut entry) != 0;
            while more && found.is_none() {
                let length = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
                if String::from_utf16_lossy(&entry.szExeFile[..length])
                    .eq_ignore_ascii_case("Snipaste.exe")
                {
                    found = Snipaste::open(entry.th32ProcessID);
                }
                more = Process32NextW(snapshot, &mut entry) != 0;
            }
            CloseHandle(snapshot);
        }
        found
    }

    fn open(process: u32) -> Option<Snipaste> {
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
            if handle.is_null() {
                return None;
            }
            let process = OwnedHandle::from_raw_handle(handle);
            let mut path = [0u16; 1024];
            let mut size = path.len() as u32;
            if QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, path.as_mut_ptr(), &mut size)
                == 0
            {
                return None;
            }
            let executable = PathBuf::from(String::from_utf16_lossy(&path[..size as usize]));
            Some(Snipaste {
                process,
                directory: executable.parent()?.to_path_buf(),
            })
        }
    }

    fn is_running(&self) -> bool {
        let mut code = 0;
        unsafe {
            GetExitCodeProcess(self.process.as_raw_handle(), &mut code) != 0
                && code == STILL_ACTIVE as u32
        }
    }
}
