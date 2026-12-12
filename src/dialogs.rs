use anyhow::Result;
use std::path::{Path, PathBuf};

#[cfg(windows)]
pub fn backup_file(save: bool, directory: &Path) -> Result<Option<PathBuf>> {
    use anyhow::{bail, ensure};
    use std::{
        ffi::OsString,
        mem::{size_of, zeroed},
        os::windows::ffi::{OsStrExt, OsStringExt},
    };
    use windows_sys::Win32::UI::{Controls::Dialogs::*, WindowsAndMessaging::GetForegroundWindow};
    let mut path = vec![0_u16; 32768];
    if save {
        for (slot, value) in path
            .iter_mut()
            .zip("NightOwl-backup.nightowl".encode_utf16())
        {
            *slot = value;
        }
    }
    let filter: Vec<_> = "NightOwl backup (*.nightowl)\0*.nightowl\0\0"
        .encode_utf16()
        .collect();
    let title: Vec<_> = if save {
        "Save current settings\0"
    } else {
        "Open a NightOwl backup\0"
    }
    .encode_utf16()
    .collect();
    let extension: Vec<_> = "nightowl\0".encode_utf16().collect();
    let mut dialog: OPENFILENAMEW = unsafe { zeroed() };
    let initial: Vec<_> = directory.as_os_str().encode_wide().chain(Some(0)).collect();
    if !save && directory.is_dir() {
        dialog.lpstrInitialDir = initial.as_ptr();
    }
    dialog.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    dialog.hwndOwner = unsafe { GetForegroundWindow() };
    dialog.lpstrFilter = filter.as_ptr();
    dialog.nFilterIndex = 1;
    dialog.lpstrFile = path.as_mut_ptr();
    dialog.nMaxFile = path.len() as u32;
    dialog.lpstrTitle = title.as_ptr();
    dialog.lpstrDefExt = extension.as_ptr();
    dialog.Flags = OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_NOTESTFILECREATE;
    if !save {
        dialog.Flags |= OFN_FILEMUSTEXIST;
    }
    let accepted = unsafe {
        if save {
            GetSaveFileNameW(&mut dialog)
        } else {
            GetOpenFileNameW(&mut dialog)
        }
    };
    if accepted == 0 {
        let code = unsafe { CommDlgExtendedError() };
        if code == 0 {
            return Ok(None);
        }
        bail!("The Windows file picker failed (error {code:#x})");
    }
    let end = path
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(path.len());
    ensure!(
        end > 0 && end < path.len(),
        "The file picker returned an invalid path"
    );
    Ok(Some(PathBuf::from(OsString::from_wide(&path[..end]))))
}

#[cfg(not(windows))]
pub fn backup_file(_save: bool, _directory: &Path) -> Result<Option<PathBuf>> {
    anyhow::bail!("Saving and restoring Windows settings requires Windows")
}
