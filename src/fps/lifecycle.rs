use anyhow::{ensure, Context, Result};
use std::{cell::RefCell, fs::File, path::Path};

pub(super) struct StateOwner<T>(*mut RefCell<T>);
impl<T> StateOwner<T> {
    pub fn new(state: T) -> Self {
        Self(Box::into_raw(Box::new(RefCell::new(state))))
    }
    pub fn pointer(&self) -> *const RefCell<T> {
        self.0
    }
    pub fn cell(&self) -> &RefCell<T> {
        unsafe { &*self.0 }
    }
}
impl<T> Drop for StateOwner<T> {
    fn drop(&mut self) {
        unsafe {
            drop(Box::from_raw(self.0));
        }
    }
}

pub(super) struct CaptureLease {
    pub session: String,
    _file: File,
}
impl CaptureLease {
    pub fn acquire(directory: &Path) -> Result<Self> {
        std::fs::create_dir_all(directory)?;
        let directory = directory
            .canonicalize()
            .context("Resolving the FPS capture directory")?;
        let mut options = std::fs::OpenOptions::new();
        options.create(true).truncate(false).read(true).write(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(3);
        }
        let file = options
            .open(directory.join("fps-capture.lock"))
            .context("Opening the FPS capture lock")?;
        fs2::FileExt::try_lock_exclusive(&file)
            .context("Another NightOwl FPS capture is already running for this account")?;
        let hash = directory
            .to_string_lossy()
            .to_lowercase()
            .bytes()
            .fold(0xcbf29ce484222325u64, |hash, byte| {
                (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
            });
        Ok(Self {
            session: format!("NightOwl-{hash:016x}"),
            _file: file,
        })
    }
}

pub(super) fn recover_session(
    session: &str,
    mut control: impl FnMut(&str, u32) -> u32,
) -> Result<()> {
    let query = control(session, 0);
    if query == 4201 {
        return Ok(());
    }
    ensure!(query == 0, "Cannot query the previous NightOwl ETW session (Windows error {query}); use the same account and elevation as the previous capture");
    let stop = control(session, 1);
    ensure!(stop == 0 || stop == 4201, "Cannot stop the previous NightOwl ETW session (Windows error {stop}); use the same account and elevation as the previous capture");
    let remaining = control(session, 0);
    ensure!(remaining == 4201, "The previous NightOwl ETW session is still present or inaccessible (Windows error {remaining})");
    Ok(())
}
