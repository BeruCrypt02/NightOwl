use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use fs2::FileExt;
use serde::{Deserialize, Serialize};

use crate::model::{Backend, Hive, Operation, PlanRow, PlanStatus, RegistryValue, Snapshot, Tweak};

const JOURNAL: &str = "recovery.dpapi";
const MAX_FILE: u64 = 8 * 1024 * 1024;
const MAX_VALUE: usize = 1024 * 1024;
const MAX_ENTRIES: usize = 512;

mod backup;
pub use backup::{BackupHistoryEntry, BackupInfo, BackupPlan};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperationPhase {
    Writing,
    Verified,
    Restoring,
    Restored,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperationEvent {
    pub id: &'static str,
    pub phase: OperationPhase,
    pub completed: usize,
    pub total: usize,
    pub value: Snapshot,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", deny_unknown_fields)]
enum Target {
    Registry {
        hive: Hive,
        key: String,
        name: String,
        value: RegistryValue,
    },
    PowerPlan {
        guid: String,
    },
    PowerValue {
        subgroup: String,
        setting: String,
        ac: u32,
    },
    Service {
        name: String,
        startup: u32,
        stop: bool,
    },
}

impl Target {
    fn of(tweak: &Tweak) -> Self {
        match &tweak.operation {
            Operation::Registry {
                hive,
                key,
                name,
                value,
            } => Self::Registry {
                hive: *hive,
                key: (*key).into(),
                name: (*name).into(),
                value: value.clone(),
            },
            Operation::PowerPlan { guid } => Self::PowerPlan {
                guid: (*guid).into(),
            },
            Operation::PowerValue {
                subgroup,
                setting,
                ac,
            } => Self::PowerValue {
                subgroup: (*subgroup).into(),
                setting: (*setting).into(),
                ac: *ac,
            },
            Operation::Service {
                name,
                startup,
                stop,
            } => Self::Service {
                name: (*name).into(),
                startup: *startup,
                stop: *stop,
            },
        }
    }

    fn address(&self) -> String {
        match self {
            Self::Registry {
                hive, key, name, ..
            } => format!(
                "registry:{hive:?}:{}:{}",
                key.to_lowercase(),
                name.to_lowercase()
            ),
            Self::PowerPlan { .. } => "power-plan".into(),
            Self::PowerValue {
                subgroup, setting, ..
            } => format!(
                "power-value:{}:{}",
                subgroup.to_ascii_lowercase(),
                setting.to_ascii_lowercase()
            ),
            Self::Service { name, .. } => format!("service:{}", name.to_lowercase()),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
enum Progress {
    Pending,
    Attempted,
    Applied,
    Restored,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    target: Target,
    before: Snapshot,
    after: Snapshot,
    progress: Progress,
    #[serde(default)]
    pending_write: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    version: u32,
    identity: String,
    entries: Vec<Entry>,
}

impl Journal {
    fn check_recovery(&self) -> Result<()> {
        ensure!(!self.pending() || self.completed(), "A previous operation needs recovery. Open Backups > Undo last before applying more changes. Originals are retained.");
        Ok(())
    }

    fn completed(&self) -> bool {
        self.entries
            .iter()
            .all(|entry| entry.progress == Progress::Applied && !entry.pending_write)
    }

    fn pending(&self) -> bool {
        self.entries
            .iter()
            .any(|entry| matches!(entry.progress, Progress::Attempted | Progress::Applied))
    }
}

#[derive(Clone)]
pub struct Engine<B: Backend> {
    backend: B,
    catalog: Vec<Tweak>,
    directory: PathBuf,
}

impl<B: Backend> Engine<B> {
    pub fn new(backend: B, catalog: Vec<Tweak>, directory: PathBuf) -> Self {
        Self {
            backend,
            catalog,
            directory,
        }
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn plan(&self, ids: &[&str]) -> Result<Vec<PlanRow>> {
        let _lock = self.lock()?;
        self.validate_catalog()?;
        let mut seen = HashSet::new();
        let mut targets = HashSet::new();
        let selected = ids
            .iter()
            .map(|id| {
                ensure!(seen.insert(*id), "Duplicate tweak ID: {id}");
                let tweak = self.find(id)?.clone();
                ensure!(
                    targets.insert(Target::of(&tweak).address()),
                    "Selected tweaks address the same setting: {id}"
                );
                Ok(tweak)
            })
            .collect::<Result<Vec<_>>>()?;
        validate_power_batch(selected.iter().map(Target::of))?;
        selected
            .into_iter()
            .map(|tweak| match self.preview_values(&tweak) {
                Ok((before, after)) => {
                    let status = if before == after {
                        PlanStatus::AlreadySet
                    } else {
                        PlanStatus::Change
                    };
                    Ok(PlanRow {
                        tweak,
                        before: Some(before),
                        after: Some(after),
                        status,
                    })
                }
                Err(error) => Ok(PlanRow {
                    tweak,
                    before: None,
                    after: None,
                    status: PlanStatus::Unavailable(format!("{error:#}")),
                }),
            })
            .collect()
    }

    pub fn apply(&self, rows: &[PlanRow]) -> Result<usize> {
        self.apply_with_progress(rows, |_| {})
    }

    pub fn apply_with_progress(
        &self,
        rows: &[PlanRow],
        mut report: impl FnMut(OperationEvent),
    ) -> Result<usize> {
        let _lock = self.lock()?;
        self.validate_catalog()?;
        let existing = self.load()?;
        if let Some(journal) = &existing {
            journal.check_recovery()?;
        }
        validate_power_batch(rows.iter().map(|row| Target::of(&row.tweak)))?;
        let mut seen = HashSet::new();
        let mut targets = HashSet::new();
        let mut entries = Vec::new();
        for row in rows {
            let tweak = self.find(row.tweak.id)?;
            ensure!(seen.insert(tweak.id), "Duplicate preview ID: {}", tweak.id);
            ensure!(
                targets.insert(Target::of(tweak).address()),
                "Preview contains overlapping setting targets"
            );
            ensure!(
                same_tweak(tweak, &row.tweak),
                "Preview no longer matches the catalog: {}",
                tweak.id
            );
            if matches!(row.status, PlanStatus::Unavailable(_)) {
                ensure!(
                    row.before.is_none() && row.after.is_none(),
                    "Unavailable preview contains snapshots: {}",
                    tweak.id
                );
                ensure!(
                    self.preview_values(tweak).is_err(),
                    "Stale unavailable preview: {} is now available; review again",
                    tweak.id
                );
                continue;
            }
            ensure!(
                !tweak.admin || self.backend.is_admin(),
                "Administrator privileges required: {}",
                tweak.id
            );
            self.backend.check_applicability(tweak)?;
            let before = row
                .before
                .as_ref()
                .context("Unavailable setting has no preview")?;
            let after = row
                .after
                .as_ref()
                .context("Unavailable setting has no preview")?;
            validate_snapshot(tweak, before)?;
            validate_snapshot(tweak, after)?;
            ensure!(
                Snapshot::desired(tweak, before)? == *after,
                "Altered intended value: {}",
                tweak.id
            );
            let expected = if before == after {
                PlanStatus::AlreadySet
            } else {
                PlanStatus::Change
            };
            ensure!(
                row.status == expected,
                "Invalid preview status: {}",
                tweak.id
            );
            ensure!(
                self.backend.read(tweak)? == *before,
                "Stale preview: {} changed externally; review again",
                tweak.id
            );
            if row.status == PlanStatus::Change {
                entries.push(Entry {
                    id: tweak.id.into(),
                    target: Target::of(tweak),
                    before: before.clone(),
                    after: after.clone(),
                    progress: Progress::Pending,
                    pending_write: false,
                });
            }
        }
        if entries.is_empty() {
            return Ok(0);
        }
        self.preserve_previous(existing.as_ref())?;
        let mut journal = Journal {
            version: 1,
            identity: self.backend.identity()?,
            entries,
        };
        ensure!(!journal.identity.is_empty(), "Native identity is empty");
        self.save(&journal)?;
        let result = self.apply_entries(&mut journal, &mut report);
        if let Err(error) = result {
            return match self.restore_entries(&mut journal, &mut report) {
                Ok(0) => Err(error.context("Apply failed; no attempted changes required rollback")),
                Ok(_) => Err(error.context("Apply failed; attempted changes were rolled back")),
                Err(rollback) => Err(error.context(format!(
                    "Apply failed; recovery remains outstanding: {rollback:#}"
                ))),
            };
        }
        Ok(journal.entries.len())
    }

    pub fn restore(&self) -> Result<usize> {
        self.restore_with_progress(|_| {})
    }

    pub fn restore_with_progress(&self, mut report: impl FnMut(OperationEvent)) -> Result<usize> {
        let _lock = self.lock()?;
        self.validate_catalog()?;
        match self.load()? {
            Some(mut journal) => self.restore_entries(&mut journal, &mut report),
            None => Ok(0),
        }
    }

    pub fn has_pending(&self) -> Result<bool> {
        let _lock = self.lock()?;
        self.validate_catalog()?;
        Ok(self.load()?.is_some_and(|journal| journal.pending()))
    }

    pub fn prepare_update(&self) -> Result<File> {
        let lock = self.lock()?;
        self.validate_catalog()?;
        if let Some(journal) = self.load()? {
            journal.check_recovery()?;
        }
        Ok(lock)
    }

    fn find(&self, id: &str) -> Result<&Tweak> {
        self.catalog
            .iter()
            .find(|tweak| tweak.id == id)
            .with_context(|| format!("Unknown catalog ID: {id}"))
    }

    fn preview_values(&self, tweak: &Tweak) -> Result<(Snapshot, Snapshot)> {
        self.backend.check_applicability(tweak)?;
        ensure!(
            !tweak.admin || self.backend.is_admin(),
            "This setting requires an elevated administrator token"
        );
        let before = self.backend.read(tweak)?;
        validate_snapshot(tweak, &before)?;
        let after = Snapshot::desired(tweak, &before)?;
        validate_snapshot(tweak, &after)?;
        Ok((before, after))
    }

    fn validate_catalog(&self) -> Result<()> {
        ensure!(self.catalog.len() <= MAX_ENTRIES, "Catalog is too large");
        let mut ids = HashSet::new();
        for tweak in &self.catalog {
            ensure!(
                !tweak.id.is_empty()
                    && tweak.id.len() <= 128
                    && tweak
                        .id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
                "Invalid catalog ID"
            );
            ensure!(ids.insert(tweak.id), "Duplicate catalog ID: {}", tweak.id);
        }
        Ok(())
    }

    fn apply_entries(
        &self,
        journal: &mut Journal,
        report: &mut dyn FnMut(OperationEvent),
    ) -> Result<()> {
        let total = journal.entries.len();
        for index in 0..total {
            let tweak = self.find(&journal.entries[index].id)?;
            self.backend.check_applicability(tweak)?;
            ensure!(
                self.read_entry(&journal.entries[index], journal.version)?
                    == journal.entries[index].before,
                "Setting changed since preview: {}",
                tweak.id
            );
            journal.entries[index].progress = Progress::Attempted;
            journal.entries[index].pending_write = true;
            if let Err(error) = self.save(journal) {
                journal.entries[index].progress = Progress::Pending;
                return Err(error);
            }
            if let Err(error) = (|| -> Result<()> {
                ensure!(
                    self.read_entry(&journal.entries[index], journal.version)?
                        == journal.entries[index].before,
                    "Setting changed while saving attempted marker: {}",
                    tweak.id
                );
                Ok(())
            })() {
                journal.entries[index].progress = Progress::Pending;
                journal.entries[index].pending_write = false;
                if let Err(persist) = self.save(journal) {
                    journal.entries[index].progress = Progress::Attempted;
                    journal.entries[index].pending_write = true;
                    return Err(error.context(format!(
                        "Could not persist the unowned conflict: {persist:#}"
                    )));
                }
                return Err(error);
            }
            journal.entries[index].pending_write = false;
            report(OperationEvent {
                id: tweak.id,
                phase: OperationPhase::Writing,
                completed: index,
                total,
                value: journal.entries[index].after.clone(),
            });
            self.write_entry(tweak, &journal.entries[index].after, journal.version)
                .with_context(|| format!("Writing {}", tweak.id))?;
            ensure!(
                self.read_entry(&journal.entries[index], journal.version)?
                    == journal.entries[index].after,
                "Readback differs from intended value: {}",
                tweak.id
            );
            journal.entries[index].progress = Progress::Applied;
            self.save(journal)?;
            report(OperationEvent {
                id: tweak.id,
                phase: OperationPhase::Verified,
                completed: index + 1,
                total,
                value: journal.entries[index].after.clone(),
            });
        }
        Ok(())
    }

    fn restore_entries(
        &self,
        journal: &mut Journal,
        report: &mut dyn FnMut(OperationEvent),
    ) -> Result<usize> {
        let mut restored = 0;
        let total = journal
            .entries
            .iter()
            .filter(|entry| matches!(entry.progress, Progress::Attempted | Progress::Applied))
            .count();
        let mut failures = Vec::new();
        for index in (0..journal.entries.len()).rev() {
            if !matches!(
                journal.entries[index].progress,
                Progress::Attempted | Progress::Applied
            ) {
                continue;
            }
            let result = (|| {
                let entry = &journal.entries[index];
                let tweak = self.find(&entry.id)?;
                ensure!(
                    !tweak.admin || self.backend.is_admin(),
                    "Administrator privileges required: {}",
                    tweak.id
                );
                let current = self.read_entry(entry, journal.version)?;
                validate_snapshot(tweak, &current)?;
                if current != entry.before {
                    ensure!(!entry.pending_write, "Recovery conflict: {} has an unconfirmed interrupted write; originals are retained for manual review", tweak.id);
                    ensure!(
                        recoverable(entry, &current),
                        "Recovery conflict: {} changed externally",
                        tweak.id
                    );
                    let before = entry.before.clone();
                    let previous_progress = entry.progress;
                    journal.entries[index].progress = Progress::Attempted;
                    if let Err(error) = self.save(journal) {
                        journal.entries[index].progress = previous_progress;
                        return Err(error);
                    }
                    if let Err(error) = (|| -> Result<()> {
                        ensure!(
                            self.read_entry(&journal.entries[index], journal.version)? == current,
                            "Recovery conflict: {} changed while saving attempted marker",
                            tweak.id
                        );
                        Ok(())
                    })() {
                        journal.entries[index].progress = previous_progress;
                        self.save(journal)
                            .context("Preserving ownership after a conflicted recovery marker")?;
                        return Err(error);
                    }
                    report(OperationEvent {
                        id: tweak.id,
                        phase: OperationPhase::Restoring,
                        completed: restored,
                        total,
                        value: journal.entries[index].before.clone(),
                    });
                    self.write_entry(tweak, &before, journal.version)
                        .with_context(|| format!("Restoring {}", tweak.id))?;
                    ensure!(
                        self.read_entry(&journal.entries[index], journal.version)? == before,
                        "Restoration readback failed: {}",
                        tweak.id
                    );
                }
                journal.entries[index].pending_write = false;
                journal.entries[index].progress = Progress::Restored;
                self.save(journal)?;
                report(OperationEvent {
                    id: tweak.id,
                    phase: OperationPhase::Restored,
                    completed: restored + 1,
                    total,
                    value: journal.entries[index].before.clone(),
                });
                Ok(())
            })();
            match result {
                Ok(()) => restored += 1,
                Err(error) => failures.push(format!("{}: {error:#}", journal.entries[index].id)),
            }
        }
        ensure!(
            failures.is_empty(),
            "Recovery incomplete: {}",
            failures.join("; ")
        );
        Ok(restored)
    }

    fn read_entry(&self, entry: &Entry, version: u32) -> Result<Snapshot> {
        let tweak = self.find(&entry.id)?;
        if version == 2 {
            self.backend.read_snapshot(tweak, Some(&entry.before))
        } else {
            self.backend.read(tweak)
        }
    }

    fn write_entry(&self, tweak: &Tweak, snapshot: &Snapshot, version: u32) -> Result<()> {
        if version == 2 {
            self.backend.write_snapshot(tweak, snapshot)
        } else {
            self.backend.write(tweak, snapshot)
        }
    }

    fn load(&self) -> Result<Option<Journal>> {
        let path = self.directory.join(JOURNAL);
        if !regular_file(&path)? {
            return Ok(None);
        }
        let file = File::open(&path).context("Opening recovery journal")?;
        ensure!(
            file.metadata()?.len() <= MAX_FILE,
            "Recovery journal exceeds the size limit"
        );
        let mut protected = Vec::new();
        file.take(MAX_FILE + 1).read_to_end(&mut protected)?;
        ensure!(
            protected.len() as u64 <= MAX_FILE,
            "Recovery journal exceeds the size limit"
        );
        let plain = self
            .backend
            .unprotect(&protected)
            .context("Recovery journal authentication failed")?;
        ensure!(
            plain.len() as u64 <= MAX_FILE,
            "Decrypted journal exceeds the size limit"
        );
        let journal: Journal =
            serde_json::from_slice(&plain).context("Invalid recovery journal schema")?;
        ensure!(
            matches!(journal.version, 1 | 2),
            "Unsupported recovery journal version"
        );
        ensure!(
            !journal.identity.is_empty() && journal.identity == self.backend.identity()?,
            "Recovery journal belongs to a different user or machine"
        );
        ensure!(
            !journal.entries.is_empty() && journal.entries.len() <= MAX_ENTRIES,
            "Invalid recovery entry count"
        );
        let mut seen = HashSet::new();
        let mut targets = HashSet::new();
        for entry in &journal.entries {
            let tweak = self.find(&entry.id)?;
            ensure!(seen.insert(entry.id.as_str()), "Duplicate recovery ID");
            ensure!(
                targets.insert(entry.target.address()),
                "Overlapping recovery targets"
            );
            ensure!(
                entry.target == Target::of(tweak),
                "Recovery target differs from compiled catalog: {}",
                entry.id
            );
            validate_snapshot(tweak, &entry.before)?;
            validate_snapshot(tweak, &entry.after)?;
            ensure!(entry.before != entry.after, "Unchanged recovery value");
            if journal.version == 1 {
                ensure!(
                    Snapshot::desired(tweak, &entry.before)? == entry.after,
                    "Altered intended recovery value: {}",
                    entry.id
                );
            } else {
                backup::validate_transition(&entry.before, &entry.after)?;
            }
        }
        if journal.version == 1 {
            validate_power_batch(journal.entries.iter().map(|entry| entry.target.clone()))?;
        } else {
            backup::validate_order(&journal.entries)?;
        }
        Ok(Some(journal))
    }

    fn save(&self, journal: &Journal) -> Result<()> {
        let plain = serde_json::to_vec(journal)?;
        ensure!(
            plain.len() as u64 <= MAX_FILE,
            "Recovery journal exceeds the size limit"
        );
        let protected = self
            .backend
            .protect(&plain)
            .context("Protecting recovery journal")?;
        ensure!(
            !protected.is_empty() && protected.len() as u64 <= MAX_FILE,
            "Invalid protected journal size"
        );
        let temp = self.directory.join("recovery.next");
        if regular_file(&temp)? {
            fs::remove_file(&temp)?;
        }
        let mut file = private_options()
            .create_new(true)
            .open(&temp)
            .context("Creating temporary recovery journal")?;
        file.write_all(&protected)?;
        file.sync_all().context("Syncing recovery journal")?;
        drop(file);
        regular_file(&self.directory.join(JOURNAL))?;
        #[cfg(windows)]
        crate::windows::replace_journal(&temp, &self.directory.join(JOURNAL))?;
        #[cfg(not(windows))]
        fs::rename(&temp, self.directory.join(JOURNAL))
            .context("Atomically replacing recovery journal")?;
        #[cfg(unix)]
        File::open(&self.directory)?
            .sync_all()
            .context("Syncing recovery directory")?;
        Ok(())
    }

    fn lock(&self) -> Result<File> {
        ensure!(
            !self.directory.as_os_str().is_empty(),
            "Recovery directory must not be empty"
        );
        let absolute = if self.directory.is_absolute() {
            self.directory.clone()
        } else {
            std::env::current_dir()?.join(&self.directory)
        };
        let mut ancestor = PathBuf::new();
        for component in absolute.components() {
            ancestor.push(component);
            match fs::symlink_metadata(&ancestor) {
                Ok(metadata) => ensure!(
                    !linked(&metadata),
                    "Recovery path contains a link or reparse point: {}",
                    ancestor.display()
                ),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        fs::create_dir_all(&self.directory).context("Creating private recovery directory")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&self.directory, fs::Permissions::from_mode(0o700))?;
        }
        #[cfg(windows)]
        crate::windows::secure_recovery_directory(&self.directory)?;
        let path = self.directory.join("recovery.lock");
        regular_file(&path)?;
        let lock = private_options()
            .create(true)
            .truncate(false)
            .open(&path)
            .context("Opening recovery lock")?;
        FileExt::try_lock_exclusive(&lock)
            .context("Another NightOwl operation holds the recovery lock")?;
        Ok(lock)
    }
}

fn same_tweak(left: &Tweak, right: &Tweak) -> bool {
    left.id == right.id
        && left.name == right.name
        && left.category == right.category
        && left.description == right.description
        && left.caution == right.caution
        && left.risk == right.risk
        && left.admin == right.admin
        && left.restart == right.restart
        && left.source == right.source
        && Target::of(left) == Target::of(right)
}

fn validate_power_batch(targets: impl IntoIterator<Item = Target>) -> Result<()> {
    let mut plan = false;
    let mut values = false;
    for target in targets {
        plan |= matches!(target, Target::PowerPlan { .. });
        values |= matches!(target, Target::PowerValue { .. });
    }
    ensure!(!(plan && values), "Choose a power plan OR individual power settings in one batch; review settings after selecting the intended plan");
    Ok(())
}

fn validate_snapshot(tweak: &Tweak, snapshot: &Snapshot) -> Result<()> {
    match (&tweak.operation, snapshot) {
        (Operation::Registry { .. }, Snapshot::Registry { value }) => {
            if let Some(value) = value {
                ensure!(
                    value.bytes.len() <= MAX_VALUE && value.kind <= 11,
                    "Unsupported registry value size or type"
                );
            }
        }
        (Operation::PowerPlan { .. }, Snapshot::PowerPlan { guid }) => {
            ensure!(valid_guid(guid), "Invalid power-plan GUID")
        }
        (
            Operation::PowerValue {
                subgroup, setting, ..
            },
            Snapshot::PowerValue { value },
        ) => {
            ensure!(
                valid_guid(subgroup) && valid_guid(setting),
                "Invalid power-setting target GUID"
            );
            ensure!(
                valid_guid(&value.scheme),
                "Invalid snapshot power-scheme GUID"
            );
        }
        (Operation::Service { .. }, Snapshot::Service { startup, running }) => {
            ensure!(
                (2..=4).contains(startup),
                "Unsupported service startup type"
            );
            ensure!(!(*startup == 4 && *running), "Disabled but running services cannot be restored safely; leave this service unchanged");
        }
        _ => bail!(
            "Snapshot type does not match catalog operation: {}",
            tweak.id
        ),
    }
    Ok(())
}

pub(crate) fn valid_guid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

fn recoverable(entry: &Entry, current: &Snapshot) -> bool {
    if *current == entry.after {
        return true;
    }
    match (&entry.before, &entry.after, current) {
        (
            Snapshot::Service {
                startup: old,
                running: was_running,
            },
            Snapshot::Service {
                startup: new,
                running: now_running,
            },
            Snapshot::Service { startup, running },
        ) if entry.progress == Progress::Attempted => {
            (*startup == *old || *startup == *new)
                && (*running == *was_running || *running == *now_running)
        }
        (
            Snapshot::PowerValue { value: old },
            Snapshot::PowerValue { value: new },
            Snapshot::PowerValue { value },
        ) if entry.progress == Progress::Attempted => {
            old.scheme == new.scheme
                && value.scheme == old.scheme
                && (value.ac == old.ac || value.ac == new.ac)
                && (value.dc == old.dc || value.dc == new.dc)
        }
        _ => false,
    }
}

fn private_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
}

fn linked(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
}

fn regular_file(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            ensure!(
                metadata.is_file() && !linked(&metadata),
                "Recovery file must be a regular file: {}",
                path.display()
            );
            #[cfg(windows)]
            crate::windows::validate_recovery_file(path)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                ensure!(metadata.nlink() == 1, "Hard-linked recovery file rejected");
            }
            Ok(true)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}
