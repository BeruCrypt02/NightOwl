use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

const MAGIC: &[u8] = b"NIGHTOWL\0\x01";
const PURPOSE: &str = "NightOwl current-state snapshot";
const MAX_HISTORY_ENTRIES: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupInfo {
    pub created: u64,
    pub saved: usize,
    pub skipped: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupHistoryEntry {
    pub path: PathBuf,
    pub info: std::result::Result<BackupInfo, String>,
}

#[derive(Clone, Debug)]
pub struct BackupPlan {
    rows: Vec<PlanRow>,
    info: BackupInfo,
    path: PathBuf,
    protected: Vec<u8>,
}

impl BackupPlan {
    pub fn rows(&self) -> &[PlanRow] {
        &self.rows
    }

    pub fn info(&self) -> &BackupInfo {
        &self.info
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Backup {
    purpose: String,
    version: u32,
    identity: String,
    created: u64,
    entries: Vec<Saved>,
    skipped: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    id: String,
    target: Target,
    snapshot: Snapshot,
}

impl Backup {
    fn info(&self) -> BackupInfo {
        BackupInfo {
            created: self.created,
            saved: self.entries.len(),
            skipped: self.skipped.clone(),
        }
    }
}

impl<B: Backend> Engine<B> {
    pub(crate) fn backup_directory(&self) -> PathBuf {
        self.directory.join("backups")
    }

    pub fn list_backups(&self) -> Result<Vec<BackupHistoryEntry>> {
        self.validate_catalog()?;
        let directory = self.backup_directory();
        validate_ancestors(&directory)?;
        let files = match fs::read_dir(&directory) {
            Ok(files) => files,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error).context("Reading backup history directory"),
        };
        let mut paths = Vec::new();
        for (index, file) in files.enumerate() {
            ensure!(
                index < MAX_HISTORY_ENTRIES,
                "Backup history directory exceeds the 256-entry limit; use Open file to review a backup"
            );
            let path = file.context("Reading backup history entry")?.path();
            if path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("nightowl"))
            {
                paths.push(path);
            }
        }
        let mut history: Vec<_> = paths
            .into_iter()
            .map(|path| BackupHistoryEntry {
                info: self
                    .load_backup(&path)
                    .map(|(backup, _)| backup.info())
                    .map_err(|error| format!("{error:#}")),
                path,
            })
            .collect();
        history.sort_by(|left, right| {
            right
                .info
                .as_ref()
                .ok()
                .map(|info| info.created)
                .cmp(&left.info.as_ref().ok().map(|info| info.created))
                .then_with(|| right.path.cmp(&left.path))
        });
        Ok(history)
    }

    pub fn create_backup(&self, path: &Path) -> Result<BackupInfo> {
        let _lock = self.lock()?;
        self.validate_catalog()?;
        validate_path(path)?;
        ensure!(!regular_file(path)?, "Backup destination already exists");
        let mut entries = Vec::new();
        let mut captured_bytes = 0usize;
        let mut skipped = Vec::new();
        let mut seen = HashSet::new();
        for tweak in &self.catalog {
            let target = Target::of(tweak);
            if !seen.insert(target.address()) {
                continue;
            }
            let mut failures = Vec::new();
            let mut captured = None;
            for alias in self
                .catalog
                .iter()
                .filter(|alias| Target::of(alias).address() == target.address())
            {
                match (|| {
                    self.backend.check_applicability(alias)?;
                    let snapshot = self.backend.read_snapshot(alias, None)?;
                    validate_snapshot(alias, &snapshot)?;
                    Ok::<_, anyhow::Error>(snapshot)
                })() {
                    Ok(snapshot) => {
                        captured = Some(Saved {
                            id: alias.id.into(),
                            target: Target::of(alias),
                            snapshot,
                        });
                        break;
                    }
                    Err(error) => failures.push(format!("{}: {error:#}", alias.id)),
                }
            }
            if let Some(saved) = captured {
                captured_bytes += serde_json::to_vec(&saved)?.len();
                ensure!(
                    captured_bytes as u64 <= MAX_FILE,
                    "Captured settings exceed the backup size limit"
                );
                entries.push(saved);
            } else {
                let mut reason = failures.join("; ");
                let mut end = reason.len().min(4096);
                while !reason.is_char_boundary(end) {
                    end -= 1;
                }
                reason.truncate(end);
                skipped.push(reason);
            }
        }
        ensure!(
            !entries.is_empty(),
            "No supported catalog targets could be captured"
        );
        validate_capture_power(&entries)?;
        for saved in &entries {
            let tweak = self.find(&saved.id)?;
            self.backend.check_applicability(tweak)?;
            ensure!(
                self.backend.read_snapshot(tweak, Some(&saved.snapshot))? == saved.snapshot,
                "Setting changed during capture: {}; retry backup",
                saved.id
            );
        }
        let backup = Backup {
            purpose: PURPOSE.into(),
            version: 1,
            identity: self.backend.identity()?,
            created: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
            entries,
            skipped,
        };
        self.save_backup(path, &backup)
    }

    fn save_backup(&self, path: &Path, backup: &Backup) -> Result<BackupInfo> {
        validate_path(path)?;
        validate_capture_power(&backup.entries)?;
        ensure!(!backup.identity.is_empty(), "Native identity is empty");
        let plain = serde_json::to_vec(&backup)?;
        ensure!(
            plain.len() as u64 <= MAX_FILE,
            "Backup exceeds the size limit"
        );
        let protected = self
            .backend
            .protect(&plain)
            .context("Authenticating backup")?;
        ensure!(
            !protected.is_empty() && (protected.len() + MAGIC.len()) as u64 <= MAX_FILE,
            "Protected backup exceeds the size limit"
        );
        let mut file = private_options()
            .create_new(true)
            .open(path)
            .context("Creating new backup; existing files cannot be overwritten")?;
        file.write_all(MAGIC)?;
        file.write_all(&protected)?;
        file.sync_all().context("Syncing backup")?;
        #[cfg(unix)]
        File::open(
            path.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new(".")),
        )?
        .sync_all()?;
        drop(file);
        let (verified, bytes) = self.load_backup(path).context("Verifying saved backup")?;
        ensure!(
            bytes[MAGIC.len()..] == protected && serde_json::to_vec(&verified)? == plain,
            "Saved backup readback differs from the captured snapshot"
        );
        Ok(verified.info())
    }

    pub fn review_backup(&self, path: &Path) -> Result<BackupPlan> {
        let _lock = self.lock()?;
        self.validate_catalog()?;
        let (backup, protected) = self.load_backup(path)?;
        let rows = self.backup_rows(&backup)?;
        Ok(BackupPlan {
            rows,
            info: backup.info(),
            path: path.to_path_buf(),
            protected,
        })
    }

    pub fn apply_backup(&self, plan: &BackupPlan) -> Result<usize> {
        self.apply_backup_with_progress(plan, |_| {})
    }

    pub fn apply_backup_with_progress(
        &self,
        plan: &BackupPlan,
        mut report: impl FnMut(OperationEvent),
    ) -> Result<usize> {
        let _lock = self.lock()?;
        self.validate_catalog()?;
        let existing = self.load()?;
        if let Some(journal) = &existing {
            journal.check_recovery()?;
        }
        let (backup, protected) = self.load_backup(&plan.path)?;
        ensure!(
            protected == plan.protected && backup.info() == plan.info,
            "Backup file changed since preview; review again"
        );
        let rows = self.backup_rows(&backup)?;
        ensure!(rows.len() == plan.rows.len(), "Backup preview changed");
        for (current, reviewed) in rows.iter().zip(&plan.rows) {
            ensure!(
                same_tweak(&current.tweak, &reviewed.tweak)
                    && current.before == reviewed.before
                    && current.after == reviewed.after
                    && current.status == reviewed.status,
                "Stale backup preview: {} changed; review again",
                current.tweak.id
            );
        }
        let power_plan = rows
            .iter()
            .find(|row| matches!(row.tweak.operation, Operation::PowerPlan { .. }))
            .map(|row| {
                (
                    row.tweak.clone(),
                    row.after.clone().expect("validated snapshot"),
                )
            });
        let verify_power_plan = || -> Result<()> {
            if let Some((tweak, expected)) = &power_plan {
                ensure!(
                    self.backend.read_snapshot(tweak, Some(expected))? == *expected,
                    "Power plan changed during backup restore: {}",
                    tweak.id
                );
            }
            Ok(())
        };
        let mut entries: Vec<_> = rows
            .into_iter()
            .filter(|row| row.status == PlanStatus::Change)
            .map(|row| Entry {
                id: row.tweak.id.into(),
                target: Target::of(&row.tweak),
                before: row.before.expect("validated snapshot"),
                after: row.after.expect("validated snapshot"),
                progress: Progress::Pending,
                pending_write: false,
            })
            .collect();
        entries.sort_by_key(|entry| matches!(entry.target, Target::PowerPlan { .. }));
        if entries.is_empty() {
            verify_power_plan()?;
            return Ok(0);
        }
        validate_order(&entries)?;
        self.preserve_previous(existing.as_ref())?;
        let mut journal = Journal {
            version: 2,
            identity: self.backend.identity()?,
            entries,
        };
        ensure!(!journal.identity.is_empty(), "Native identity is empty");
        self.save(&journal)?;
        if let Err(error) = self
            .apply_entries(&mut journal, &mut report)
            .and_then(|()| verify_power_plan())
        {
            return match self.restore_entries(&mut journal, &mut report) {
                Ok(0) => {
                    Err(error
                        .context("Backup restore failed; no attempted changes required rollback"))
                }
                Ok(_) => {
                    Err(error.context("Backup restore failed; attempted changes were rolled back"))
                }
                Err(rollback) => Err(error.context(format!(
                    "Backup restore failed; recovery remains outstanding: {rollback:#}"
                ))),
            };
        }
        Ok(journal.entries.len())
    }

    pub(super) fn preserve_previous(&self, journal: Option<&Journal>) -> Result<()> {
        let Some(journal) = journal.filter(|journal| journal.pending()) else {
            return Ok(());
        };
        journal.check_recovery()?;
        for entry in &journal.entries {
            let current = self.read_entry(entry, journal.version)?;
            ensure!(
                current == entry.before || current == entry.after,
                "Recovery conflict: {} changed externally. Open Backups > Undo last; originals are retained.",
                entry.id
            );
        }
        let directory = self.backup_directory();
        validate_path(&directory.join("originals.nightowl"))?;
        fs::create_dir_all(&directory).context("Creating automatic backup directory")?;
        let time = SystemTime::now().duration_since(UNIX_EPOCH)?;
        let path = directory.join(format!(
            "before-{}-{}.nightowl",
            time.as_secs(),
            time.subsec_nanos()
        ));
        let backup = Backup {
            purpose: PURPOSE.into(),
            version: 1,
            identity: journal.identity.clone(),
            created: time.as_secs(),
            entries: journal
                .entries
                .iter()
                .map(|entry| Saved {
                    id: entry.id.clone(),
                    target: entry.target.clone(),
                    snapshot: entry.before.clone(),
                })
                .collect(),
            skipped: Vec::new(),
        };
        self.save_backup(&path, &backup)
            .context("Preserving originals from the previous completed operation")?;
        Ok(())
    }

    fn backup_rows(&self, backup: &Backup) -> Result<Vec<PlanRow>> {
        backup
            .entries
            .iter()
            .map(|saved| {
                let tweak = self.find(&saved.id)?;
                self.backend.check_applicability(tweak)?;
                ensure!(
                    !tweak.admin || self.backend.is_admin(),
                    "Administrator privileges required: {}",
                    tweak.id
                );
                let before = self.backend.read_snapshot(tweak, Some(&saved.snapshot))?;
                validate_snapshot(tweak, &before)?;
                let mut after = saved.snapshot.clone();
                if let (
                    Snapshot::PowerValue { value: current },
                    Snapshot::PowerValue { value: wanted },
                ) = (&before, &mut after)
                {
                    ensure!(
                        current.scheme == wanted.scheme,
                        "Power snapshot scheme differs from the requested context"
                    );
                    wanted.dc = current.dc;
                }
                validate_transition(&before, &after)?;
                let status = if before == after {
                    PlanStatus::AlreadySet
                } else {
                    PlanStatus::Change
                };
                Ok(PlanRow {
                    tweak: tweak.clone(),
                    before: Some(before),
                    after: Some(after),
                    status,
                })
            })
            .collect()
    }

    fn load_backup(&self, path: &Path) -> Result<(Backup, Vec<u8>)> {
        validate_path(path)?;
        ensure!(regular_file(path)?, "Backup file does not exist");
        let file = File::open(path).context("Opening backup")?;
        ensure!(
            file.metadata()?.len() <= MAX_FILE,
            "Backup exceeds the size limit"
        );
        let mut bytes = Vec::new();
        file.take(MAX_FILE + 1).read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() as u64 <= MAX_FILE && bytes.starts_with(MAGIC),
            "Invalid backup magic/version or size"
        );
        let plain = self
            .backend
            .unprotect(&bytes[MAGIC.len()..])
            .context("Backup authentication failed")?;
        ensure!(
            plain.len() as u64 <= MAX_FILE,
            "Decrypted backup exceeds the size limit"
        );
        let backup: Backup = serde_json::from_slice(&plain).context("Invalid backup schema")?;
        ensure!(
            backup.purpose == PURPOSE && backup.version == 1 && backup.created > 0,
            "Unsupported backup purpose/version/date"
        );
        ensure!(
            !backup.identity.is_empty() && backup.identity == self.backend.identity()?,
            "Backup belongs to a different user or machine"
        );
        ensure!(
            !backup.entries.is_empty()
                && backup.entries.len() <= MAX_ENTRIES
                && backup.skipped.len() <= MAX_ENTRIES
                && backup
                    .skipped
                    .iter()
                    .all(|reason| !reason.is_empty() && reason.len() <= 4096),
            "Invalid backup entry/skip count"
        );
        let mut ids = HashSet::new();
        let mut targets = HashSet::new();
        for saved in &backup.entries {
            let tweak = self.find(&saved.id)?;
            ensure!(
                ids.insert(&saved.id) && targets.insert(saved.target.address()),
                "Duplicate backup target or ID"
            );
            ensure!(
                saved.target == Target::of(tweak),
                "Backup target differs from compiled catalog: {}",
                saved.id
            );
            validate_snapshot(tweak, &saved.snapshot)?;
        }
        validate_capture_power(&backup.entries)?;
        Ok((backup, bytes))
    }
}

fn validate_path(path: &Path) -> Result<()> {
    ensure!(
        path.extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("nightowl")),
        "Backup file must use the .nightowl extension"
    );
    validate_ancestors(path)
}

fn validate_ancestors(path: &Path) -> Result<()> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let mut ancestor = PathBuf::new();
    for component in absolute.components() {
        #[cfg(windows)]
        if let std::path::Component::Normal(name) = component {
            ensure!(
                !name.to_string_lossy().contains(':'),
                "Alternate data streams are not supported backup paths"
            );
        }
        ancestor.push(component);
        match fs::symlink_metadata(&ancestor) {
            Ok(metadata) => ensure!(
                !linked(&metadata),
                "Backup path contains a link or reparse point"
            ),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

fn validate_capture_power(entries: &[Saved]) -> Result<()> {
    let mut scheme: Option<&str> = None;
    for saved in entries {
        let current = match &saved.snapshot {
            Snapshot::PowerPlan { guid } => guid,
            Snapshot::PowerValue { value } => &value.scheme,
            _ => continue,
        };
        ensure!(
            scheme.is_none_or(|scheme| scheme.eq_ignore_ascii_case(current)),
            "Power plan changed during capture or backup has inconsistent power context"
        );
        scheme = Some(current);
    }
    Ok(())
}

pub(super) fn validate_transition(before: &Snapshot, after: &Snapshot) -> Result<()> {
    if let (Snapshot::PowerValue { value: old }, Snapshot::PowerValue { value: new }) =
        (before, after)
    {
        ensure!(
            old.scheme == new.scheme && old.dc == new.dc,
            "Backup restore cannot change power context or battery/DC values"
        );
    }
    Ok(())
}

pub(super) fn validate_order(entries: &[Entry]) -> Result<()> {
    let mut plan_seen = false;
    let mut scheme = None;
    for entry in entries {
        ensure!(
            !plan_seen,
            "Backup power plan must be the final recovery entry"
        );
        plan_seen = matches!(entry.target, Target::PowerPlan { .. });
        if let Snapshot::PowerValue { value } = &entry.after {
            ensure!(
                scheme.is_none_or(|scheme: &str| scheme == value.scheme),
                "Backup recovery has inconsistent power schemes"
            );
            scheme = Some(value.scheme.as_str());
        }
        if let Snapshot::PowerPlan { guid } = &entry.after {
            ensure!(
                scheme.is_none_or(|scheme| scheme == guid),
                "Backup plan differs from restored power settings"
            );
        }
    }
    Ok(())
}
