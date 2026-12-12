use super::receipt::secure_path;
use super::*;
use std::{
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::System::Threading::{
    CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, DETACHED_PROCESS,
};

const HELPER: &str = include_str!("../../scripts/Update-NightOwl.ps1");

pub struct Staged {
    release: Release,
    destination: PathBuf,
    directory: PathBuf,
    current_hash: String,
}

fn command(mode: &str) -> Result<Command> {
    let mut command = Command::new(
        crate::system::system_directory()?.join(r"WindowsPowerShell\v1.0\powershell.exe"),
    );
    let parameters = if mode == "Check" {
        String::new()
    } else {
        " -Version $env:NIGHTOWL_UPDATE_VERSION -Digest $env:NIGHTOWL_UPDATE_DIGEST -Size $env:NIGHTOWL_UPDATE_SIZE -Destination $env:NIGHTOWL_UPDATE_DESTINATION -StageDirectory $env:NIGHTOWL_UPDATE_STAGE -ParentId $env:NIGHTOWL_UPDATE_PARENT -ExpectedCurrentHash $env:NIGHTOWL_UPDATE_CURRENT_HASH".into()
    };
    command
        .env_remove("NIGHTOWL_UPDATE_FAILURE")
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!("& {{\n{HELPER}\n}} -Mode {mode}{parameters}"));
    Ok(command)
}

fn output(command: &mut Command, timeout: Duration) -> Result<String> {
    command.creation_flags(CREATE_NO_WINDOW);
    let (bytes, notes) = crate::system::run_inventory_command(command, timeout, 1024 * 1024)?;
    ensure!(
        notes.is_empty(),
        "Update helper failed: {}",
        notes
            .join("; ")
            .replace("Hardware collection", "Update")
            .replace("Hardware collector", "Update helper")
            .replace("Hardware output", "Update output")
    );
    Ok(String::from_utf8(bytes)
        .context("Update helper returned invalid UTF-8")?
        .trim_start_matches('\u{feff}')
        .trim()
        .to_owned())
}

pub fn check() -> Result<Release> {
    let mut command = command("Check")?;
    let json = output(&mut command, Duration::from_secs(25))?;
    Release::parse(&json)
}

fn parameters(command: &mut Command, release: &Release, destination: &Path, directory: &Path) {
    command
        .env("NIGHTOWL_UPDATE_VERSION", &release.tag)
        .env("NIGHTOWL_UPDATE_DIGEST", &release.digest)
        .env("NIGHTOWL_UPDATE_SIZE", release.size.to_string())
        .env("NIGHTOWL_UPDATE_DESTINATION", destination)
        .env("NIGHTOWL_UPDATE_STAGE", directory)
        .env("NIGHTOWL_UPDATE_PARENT", std::process::id().to_string())
        .env("NIGHTOWL_UPDATE_CURRENT_HASH", "");
}

pub fn stage(release: &Release) -> Result<Staged> {
    ensure!(
        release.newer_than(env!("CARGO_PKG_VERSION"))?,
        "The reviewed release is not newer"
    );
    let destination = std::env::current_exe()?;
    secure_path(&destination)?;
    let root = crate::system::data_directory()?.join("updates");
    secure_path(&root)?;
    fs::create_dir_all(&root)?;
    crate::windows::secure_recovery_directory(&root)?;
    let directory = root.join(format!(
        "stage-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    fs::create_dir(&directory)?;
    crate::windows::secure_recovery_directory(&directory)?;
    let mut command = command("Stage")?;
    parameters(&mut command, release, &destination, &directory);
    let json = output(&mut command, Duration::from_secs(220))?;
    #[derive(Deserialize)]
    struct ResultData {
        staged: bool,
        current_hash: String,
    }
    let result: ResultData =
        serde_json::from_str(&json).context("Invalid staged update receipt")?;
    ensure!(
        result.staged
            && result.current_hash.len() == 64
            && result.current_hash.bytes().all(|c| c.is_ascii_hexdigit()),
        "Update helper did not verify the current executable"
    );
    Ok(Staged {
        release: release.clone(),
        destination,
        directory,
        current_hash: result.current_hash,
    })
}

pub fn start_install(staged: &Staged) -> Result<()> {
    secure_path(&staged.directory)?;
    secure_path(&staged.destination)?;
    let mut command = command("Install")?;
    parameters(
        &mut command,
        &staged.release,
        &staged.destination,
        &staged.directory,
    );
    command
        .env("NIGHTOWL_UPDATE_CURRENT_HASH", &staged.current_hash)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS);
    let pointer = super::receipt::publish_pointer(&staged.directory)?;
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            fs::remove_file(&pointer)?;
            return Err(error).context("Cannot start the update installer");
        }
    };
    let started = Instant::now();
    loop {
        if staged.directory.join("ready").is_file() {
            return Ok(());
        }
        if let Some(status) = child.try_wait()? {
            fs::remove_file(&pointer)?;
            anyhow::bail!(
                "Update installer exited before accepting the handoff ({status}). Details: {}",
                staged.directory.join("result.json").display()
            );
        }
        if started.elapsed() > Duration::from_secs(8) {
            child
                .kill()
                .context("Update installer did not accept handoff and could not be stopped")?;
            let _ = child.wait();
            fs::remove_file(&pointer)?;
            anyhow::bail!("Update installer did not accept the handoff; the console remains open");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

pub fn take_notice() -> Result<Option<String>> {
    let fallback = std::env::var("NIGHTOWL_UPDATE_FAILURE")
        .ok()
        .map(|message| safe_notes(&message));
    let notice = super::receipt::take_notice(&crate::system::data_directory()?.join("updates"));
    match (fallback, notice) {
        (Some(failure), Ok(notice)) => Ok(Some(format!(
            "Previous update needs attention: {failure}\n{}",
            notice.unwrap_or_default()
        ))),
        (Some(failure), Err(error)) => Ok(Some(format!(
            "Previous update needs attention: {failure}\nCould not read receipt: {error:#}"
        ))),
        (None, notice) => notice,
    }
}
