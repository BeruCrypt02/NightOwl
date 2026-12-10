use anyhow::Result;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(windows)]
#[path = "fps/lifecycle.rs"]
mod lifecycle;
#[cfg(windows)]
#[path = "fps/metrics.rs"]
mod metrics;
#[cfg(windows)]
#[path = "fps/native.rs"]
mod native;

#[cfg(windows)]
pub use native::{
    prepare, set_reduced_motion, start, start_for_pid, start_for_pid_cancellable, Overlay,
};

#[cfg(not(windows))]
pub fn start_for_pid_cancellable(
    process_name: &str,
    pid: u32,
    stop: std::sync::Arc<AtomicBool>,
) -> Result<Overlay> {
    check_cancelled(&stop)?;
    start_for_pid(process_name, pid)
}

fn check_cancelled(stop: &AtomicBool) -> Result<()> {
    anyhow::ensure!(
        !stop.load(Ordering::Acquire),
        "Cancelled: FPS overlay startup"
    );
    Ok(())
}

#[cfg(not(windows))]
pub struct Overlay;

#[cfg(not(windows))]
pub fn start(_process_name: &str) -> Result<Overlay> {
    anyhow::bail!("The FPS overlay requires Windows 10/11 x64 and a running game process")
}

#[cfg(not(windows))]
pub fn start_for_pid(_process_name: &str, _pid: u32) -> Result<Overlay> {
    anyhow::bail!("The FPS overlay requires Windows 10/11 x64")
}

#[cfg(not(windows))]
pub fn prepare() -> Result<()> {
    anyhow::bail!("PresentMon requires Windows x64")
}

#[cfg(not(windows))]
pub fn set_reduced_motion(_enabled: bool) {}

#[cfg(not(windows))]
impl Overlay {
    pub fn stop(&mut self) -> Result<()> {
        Ok(())
    }

    pub fn is_running(&self) -> bool {
        false
    }
}

pub fn run(process_name: &str) -> Result<()> {
    #[cfg(windows)]
    metrics::validate_target(process_name)?;
    prepare()?;
    let mut overlay = start(process_name)?;
    while overlay.is_running() {
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    overlay.stop()
}
