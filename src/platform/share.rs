//! Passing files on to other programs, and keeping them where the reader wants.
//!
//! The Mac and Windows have a share menu of their own. Linux has none that all
//! desktops share, so there a picture is copied instead. In a browser and in the
//! Android app the page brings the functions used here: `web/index.html` and
//! `bridge.js`.

use crate::export::{File, Kind};
use serde::Deserialize;

/// How a file can be passed on here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// The system asks with whom.
    Menu,
    /// Only the clipboard, and only for a picture.
    Copy,
    None,
}

/// What became of it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Outcome {
    Shared,
    Copied,
    /// Where, if the reader has not just said so.
    Saved { place: String },
    /// The reader thought better of it.
    Left,
    Failed,
}

#[cfg(target_family = "wasm")]
mod imp {
    use super::{File, Kind, Outcome, Way};
    use crate::platform::reminders::{answered, host};
    use js_sys::{Array, Object, Reflect, Uint8Array};
    use wasm_bindgen::JsValue;

    pub fn way(kind: Kind) -> Way {
        let answer = host("vesperCanShare").and_then(|can| can.call1(&JsValue::NULL, &kind.mime().into()).ok());
        match answer.and_then(|a| a.as_string()).as_deref() {
            Some("share") => Way::Menu,
            Some("copy") => Way::Copy,
            _ => Way::None,
        }
    }

    /// Calls the page at once, while the browser still counts the reader's tap.
    fn hand(name: &str, files: &[File]) -> impl Future<Output = Outcome> + use<> {
        let list = Array::new();
        for file in files {
            let object = Object::new();
            let set = |key: &str, value: JsValue| Reflect::set(&object, &key.into(), &value);
            let _ = set("name", file.name.as_str().into());
            let _ = set("type", file.kind.mime().into());
            let _ = set("bytes", Uint8Array::from(file.bytes.as_slice()).into());
            list.push(&object);
        }
        let promise = host(name).and_then(|give| give.call1(&JsValue::NULL, &list).ok());
        async move {
            let Some(promise) = promise else { return Outcome::Failed };
            let answer = answered(promise).await;
            answer.and_then(|a| serde_json::from_slice(&a).ok()).unwrap_or(Outcome::Failed)
        }
    }

    pub fn share(files: &[File]) -> impl Future<Output = Outcome> + use<> {
        hand("vesperShare", files)
    }

    pub fn save(files: &[File]) -> impl Future<Output = Outcome> + use<> {
        hand("vesperSave", files)
    }
}

#[cfg(not(target_family = "wasm"))]
mod imp {
    use super::{File, Kind, Outcome, Way};
    use std::path::{Path, PathBuf};

    pub fn way(kind: Kind) -> Way {
        if cfg!(any(target_os = "macos", windows)) {
            Way::Menu
        } else if kind == Kind::Picture {
            Way::Copy
        } else {
            Way::None
        }
    }

    /// Opens the system's share menu. Must run on the main thread, and not while
    /// GPUI is handling an event, as the menu handles events itself.
    pub async fn share(files: Vec<File>) -> Outcome {
        let folder = std::env::temp_dir().join(format!("vesper-shared-{}", std::process::id()));
        // What was shared before has been read by now.
        let _ = std::fs::remove_dir_all(&folder);
        match write_all(&folder, &files).map_err(anyhow::Error::from).and_then(|paths| open_menu(&paths, &files)) {
            Ok(()) => Outcome::Shared,
            Err(err) => {
                log::warn!("could not share: {err:#}");
                Outcome::Failed
            }
        }
    }

    /// Writes files into a folder, beside whatever is there.
    pub fn write_all(folder: &Path, files: &[File]) -> std::io::Result<Vec<PathBuf>> {
        std::fs::create_dir_all(folder)?;
        files
            .iter()
            .map(|file| {
                let path = free_name(folder, &file.name);
                std::fs::write(&path, &file.bytes)?;
                Ok(path)
            })
            .collect()
    }

    /// `Name.png`, or `Name 2.png` if there is one already.
    fn free_name(folder: &Path, name: &str) -> PathBuf {
        let (stem, end) = name.rsplit_once('.').unwrap_or((name, ""));
        std::iter::once(name.to_string())
            .chain((2..).map(|n| format!("{stem} {n}.{end}")))
            .map(|name| folder.join(name))
            .find(|path| !path.exists())
            .expect("there is always another number")
    }

    #[cfg(target_os = "macos")]
    fn open_menu(paths: &[PathBuf], _: &[File]) -> anyhow::Result<()> {
        super::macos::open_menu(paths)
    }

    #[cfg(windows)]
    fn open_menu(paths: &[PathBuf], files: &[File]) -> anyhow::Result<()> {
        let title = files.first().map_or("Vesper", |f| f.name.rsplit_once('.').map_or(&*f.name, |n| n.0));
        super::windows::open_menu(paths, title)
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    fn open_menu(_: &[PathBuf], _: &[File]) -> anyhow::Result<()> {
        anyhow::bail!("there is no share menu here")
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn nothing_in_a_folder_is_overwritten() {
            let folder = crate::platform::data_dir().unwrap().join("share");
            let file = |bytes: &[u8]| File { name: "John 3.16 KJV.png".into(), kind: Kind::Picture, bytes: bytes.into() };
            let paths = write_all(&folder, &[file(b"1"), file(b"2")]).unwrap();
            assert!(paths[1].ends_with("John 3.16 KJV 2.png"));
            assert_eq!(std::fs::read(&paths[0]).unwrap(), b"1");
            std::fs::remove_dir_all(folder).unwrap();
        }
    }
}

pub use imp::{share, way};
#[cfg(target_family = "wasm")]
pub use imp::save;
#[cfg(not(target_family = "wasm"))]
pub use imp::write_all;

#[cfg(target_os = "macos")]
mod macos {
    use anyhow::Result;
    use std::ffi::{CStr, CString, c_char, c_void};
    use std::os::unix::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicPtr, Ordering};

    type Id = *mut c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Point {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    struct Rect {
        origin: Point,
        size: Point,
    }

    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> Id;
        fn sel_registerName(name: *const c_char) -> Id;
        fn objc_msgSend();
    }

    /// Sends a message, with the types of what it takes and gives.
    macro_rules! send {
        ($to:expr, $name:literal $(, $arg:expr => $ty:ty)* ; $ret:ty) => {{
            type Send = unsafe extern "C" fn(Id, Id $(, $ty)*) -> $ret;
            let send: Send = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            send($to, sel_registerName($name.as_ptr()) $(, $arg)*)
        }};
    }

    fn class(name: &CStr) -> Result<Id> {
        let class = unsafe { objc_getClass(name.as_ptr()) };
        anyhow::ensure!(!class.is_null(), "there is no {name:?}");
        Ok(class)
    }

    /// An array of file addresses.
    fn addresses(paths: &[PathBuf]) -> Result<Id> {
        let (array, string, url) = (class(c"NSMutableArray")?, class(c"NSString")?, class(c"NSURL")?);
        unsafe {
            let list = send!(array, c"array"; Id);
            for path in paths {
                let path = CString::new(path.as_os_str().as_bytes())?;
                let path = send!(string, c"stringWithUTF8String:", path.as_ptr() => *const c_char; Id);
                anyhow::ensure!(!path.is_null(), "a path that is not text");
                let url = send!(url, c"fileURLWithPath:", path => Id; Id);
                send!(list, c"addObject:", url => Id; ());
            }
            Ok(list)
        }
    }

    /// Shows the share menu where the mouse is.
    pub fn open_menu(paths: &[PathBuf]) -> Result<()> {
        /// The menu is kept while it may be open, which is until the next one.
        static OPEN: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
        const BELOW: usize = 1;
        let items = addresses(paths)?;
        unsafe {
            let app = send!(class(c"NSApplication")?, c"sharedApplication"; Id);
            let window = send!(app, c"keyWindow"; Id);
            let view = if window.is_null() { window } else { send!(window, c"contentView"; Id) };
            anyhow::ensure!(!view.is_null(), "no window to show the menu in");
            let mouse = send!(window, c"mouseLocationOutsideOfEventStream"; Point);
            let origin = send!(view, c"convertPoint:fromView:", mouse => Point, std::ptr::null_mut() => Id; Point);
            let menu = send!(class(c"NSSharingServicePicker")?, c"alloc"; Id);
            let menu = send!(menu, c"initWithItems:", items => Id; Id);
            anyhow::ensure!(!menu.is_null(), "no share menu");
            let before = OPEN.swap(menu, Ordering::AcqRel);
            if !before.is_null() {
                send!(before, c"release"; ());
            }
            let place = Rect { origin, size: Point { x: 1.0, y: 1.0 } };
            send!(menu, c"showRelativeToRect:ofView:preferredEdge:", place => Rect, view => Id, BELOW => usize; ());
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn files_are_named_to_the_system() {
            let paths = [PathBuf::from("/tmp/John 3.16 KJV.png"), PathBuf::from("/tmp/בראשית 1.pdf")];
            let list = addresses(&paths).unwrap();
            let count = unsafe { send!(list, c"count"; usize) };
            assert_eq!(count, 2);
            for (i, wanted) in paths.iter().enumerate() {
                let path = unsafe {
                    let url = send!(list, c"objectAtIndex:", i => usize; Id);
                    let path = send!(url, c"path"; Id);
                    CStr::from_ptr(send!(path, c"UTF8String"; *const c_char))
                };
                assert_eq!(path.to_str().unwrap(), wanted.to_str().unwrap());
            }
        }
    }
}

#[cfg(windows)]
#[path = "share_windows.rs"]
mod windows;

#[cfg(test)]
mod tests {
    use super::Outcome;

    #[test]
    fn answers_of_the_page_are_understood() {
        let read = |json| serde_json::from_str::<Outcome>(json).unwrap();
        assert_eq!(read(r#"{"state":"shared","place":""}"#), Outcome::Shared);
        assert_eq!(read(r#"{"state":"copied","place":""}"#), Outcome::Copied);
        assert_eq!(read(r#"{"state":"left","place":""}"#), Outcome::Left);
        assert_eq!(read(r#"{"state":"failed","place":""}"#), Outcome::Failed);
        assert_eq!(read(r#"{"state":"saved","place":"your pictures"}"#), Outcome::Saved { place: "your pictures".into() });
    }
}
