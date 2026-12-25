//! The share menu of Windows.

use anyhow::{Context, Result};
use std::path::PathBuf;
use windows::ApplicationModel::DataTransfer::{DataRequestedEventArgs, DataTransferManager};
use windows::Foundation::TypedEventHandler;
use windows::Storage::{IStorageItem, StorageFile};
use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows::Win32::UI::Shell::IDataTransferManagerInterop;
use windows::core::{HSTRING, Interface, factory};
use windows_collections::IIterable;

/// Objects that Windows lets any thread use, though their Rust types don't say so.
struct Agile<T>(T);

// SAFETY: made only of a StorageFile, which Windows documents as agile, and of
// a list from `windows_collections`, whose objects all are.
unsafe impl<T> Send for Agile<T> {}

impl<T> Agile<T> {
    fn get(&self) -> &T {
        &self.0
    }
}

pub fn open_menu(paths: &[PathBuf], title: &str) -> Result<()> {
    // Windows looks files up in the background, and must not be waited for on
    // the thread that has the window.
    let names: Vec<HSTRING> = paths.iter().map(|p| HSTRING::from(p.as_path())).collect();
    let files = std::thread::spawn(move || {
        let find = |name| StorageFile::GetFileFromPathAsync(name)?.join();
        names.iter().map(find).collect::<windows::core::Result<Vec<StorageFile>>>().map(Agile)
    })
    .join()
    .ok()
    .context("looking up the files failed")??;
    let files = files.get().iter().map(|f| f.cast().map(Some)).collect::<windows::core::Result<Vec<Option<IStorageItem>>>>()?;
    let files = Agile(IIterable::<IStorageItem>::from(files));
    let title = HSTRING::from(title);

    let window = unsafe { GetActiveWindow() };
    anyhow::ensure!(!window.is_invalid(), "no window to share from");
    let interop: IDataTransferManagerInterop = factory::<DataTransferManager, IDataTransferManagerInterop>()?;
    let manager: DataTransferManager = unsafe { interop.GetForWindow(window)? };
    // Asked for once, and not again when something else is shared later.
    let token = std::sync::Arc::new(std::sync::Mutex::new(None::<i64>));
    let own = token.clone();
    let added = manager.DataRequested(&TypedEventHandler::<DataTransferManager, DataRequestedEventArgs>::new(
        move |manager, args| {
            let data = args.ok()?.Request()?.Data()?;
            data.Properties()?.SetTitle(&title)?;
            data.SetStorageItemsReadOnly(files.get())?;
            if let (Ok(manager), Some(token)) = (manager.ok(), own.lock().ok().and_then(|mut t| t.take())) {
                manager.RemoveDataRequested(token)?;
            }
            Ok(())
        },
    ))?;
    if let Ok(mut token) = token.lock() {
        *token = Some(added);
    }
    unsafe { interop.ShowShareUIForWindow(window)? };
    Ok(())
}
