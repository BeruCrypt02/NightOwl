use super::*;
use crate::model::{Category, Hive, Operation, PlanStatus, RegistryValue, Risk, Snapshot};
use fs2::FileExt;
use std::cell::{Cell, RefCell};
use std::collections::{hash_map::RandomState, HashMap, VecDeque};
use std::fs::{self, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

struct Directory(PathBuf);

impl Directory {
    fn new() -> Self {
        let root = std::env::var_os("OPENCODE_TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let path = root.join(format!(
            "nightowl-engine-{}-{}",
            std::process::id(),
            NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[derive(Clone)]
struct Fake(Rc<FakeState>);

struct FakeState {
    values: RefCell<HashMap<String, Snapshot>>,
    writes: RefCell<Vec<String>>,
    faults: RefCell<VecDeque<(usize, Fault)>>,
    identity: RefCell<String>,
    key: RandomState,
    directory: PathBuf,
    admin: Cell<bool>,
    next_read_fails: Cell<bool>,
    pending_external_edit: RefCell<Option<(&'static str, Snapshot)>>,
    expected_entries: Cell<usize>,
    protect_calls: Cell<usize>,
    fail_protect: Cell<Option<usize>>,
    unavailable: RefCell<HashSet<String>>,
}

enum Fault {
    Before,
    After,
    Ignore,
    Readback,
    PartialService,
    PartialPower,
    ExternalPower { ac: u32, dc: u32 },
}

impl Fake {
    fn new(directory: &Directory) -> Self {
        Self(Rc::new(FakeState {
            values: RefCell::new(
                [
                    ("a".into(), registry(10)),
                    ("b".into(), registry(20)),
                    ("c".into(), registry(30)),
                ]
                .into(),
            ),
            writes: RefCell::new(Vec::new()),
            faults: RefCell::new(VecDeque::new()),
            identity: RefCell::new("S-1-test@machine".into()),
            key: RandomState::new(),
            directory: directory.0.clone(),
            admin: Cell::new(true),
            next_read_fails: Cell::new(false),
            pending_external_edit: RefCell::new(None),
            expected_entries: Cell::new(0),
            protect_calls: Cell::new(0),
            fail_protect: Cell::new(None),
            unavailable: RefCell::new(HashSet::new()),
        }))
    }

    fn set(&self, id: &str, value: Snapshot) {
        self.0.values.borrow_mut().insert(id.into(), value);
    }
    fn value(&self, id: &str) -> Snapshot {
        self.0.values.borrow()[id].clone()
    }
    fn fault(&self, call: usize, fault: Fault) {
        self.0.faults.borrow_mut().push_back((call, fault));
    }
    fn journal(&self) -> serde_json::Value {
        serde_json::from_slice(
            &self
                .unprotect(&fs::read(self.0.directory.join("recovery.dpapi")).unwrap())
                .unwrap(),
        )
        .unwrap()
    }
    fn replace_journal(&self, payload: &serde_json::Value) {
        fs::write(
            self.0.directory.join("recovery.dpapi"),
            self.protect(&serde_json::to_vec(payload).unwrap()).unwrap(),
        )
        .unwrap();
    }
    fn tag(&self, bytes: &[u8]) -> [u8; 8] {
        let mut mac = self.0.key.build_hasher();
        mac.write(bytes);
        mac.finish().to_le_bytes()
    }
}

impl Backend for Fake {
    fn check_applicability(&self, tweak: &Tweak) -> Result<()> {
        ensure!(
            !self.0.unavailable.borrow().contains(tweak.id),
            "Component is unavailable"
        );
        Ok(())
    }
    fn read(&self, tweak: &Tweak) -> Result<Snapshot> {
        if self.0.next_read_fails.replace(false) {
            bail!("Injected read failure");
        }
        Ok(self.value(tweak.id))
    }
    fn write(&self, tweak: &Tweak, value: &Snapshot) -> Result<()> {
        let journal = self.journal();
        assert!(journal["entries"].as_array().unwrap().len() >= self.0.expected_entries.get());
        let entry = journal["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == tweak.id)
            .unwrap();
        assert_eq!(entry["progress"], "Attempted");
        self.0.writes.borrow_mut().push(tweak.id.into());
        let call = self.0.writes.borrow().len();
        let fault = {
            let mut faults = self.0.faults.borrow_mut();
            if faults.front().is_some_and(|(n, _)| *n == call) {
                faults.pop_front().map(|(_, f)| f)
            } else {
                None
            }
        };
        if fault.is_some() {
            if let Some((id, external)) = self.0.pending_external_edit.borrow_mut().take() {
                self.set(id, external);
            }
        }
        match fault {
            Some(Fault::Before) => bail!("Injected write failure"),
            Some(Fault::Ignore) => Ok(()),
            Some(Fault::After) => {
                self.set(tweak.id, value.clone());
                bail!("Injected partial write");
            }
            Some(Fault::Readback) => {
                self.set(tweak.id, value.clone());
                self.0.next_read_fails.set(true);
                Ok(())
            }
            Some(Fault::PartialService) => {
                let Snapshot::Service { startup, .. } = value else {
                    panic!("Expected service snapshot")
                };
                let Snapshot::Service { running, .. } = self.value(tweak.id) else {
                    panic!("Expected service snapshot")
                };
                self.set(
                    tweak.id,
                    Snapshot::Service {
                        startup: *startup,
                        running,
                    },
                );
                bail!("Service startup changed but running transition failed");
            }
            Some(Fault::PartialPower) => {
                let Snapshot::PowerValue { value: requested } = value else {
                    panic!("Expected power snapshot")
                };
                let Snapshot::PowerValue { value: current } = self.value(tweak.id) else {
                    panic!("Expected power snapshot")
                };
                self.set(tweak.id, power(&current.scheme, requested.ac, current.dc));
                bail!("Power AC changed but activation failed");
            }
            Some(Fault::ExternalPower { ac, dc }) => {
                let Snapshot::PowerValue { value: requested } = value else {
                    panic!("Expected power snapshot")
                };
                self.set(tweak.id, power(&requested.scheme, ac, dc));
                bail!("Recovery conflict: external power values left untouched");
            }
            None => {
                self.set(tweak.id, value.clone());
                Ok(())
            }
        }
    }
    fn identity(&self) -> Result<String> {
        Ok(self.0.identity.borrow().clone())
    }
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>> {
        let call = self.0.protect_calls.get() + 1;
        self.0.protect_calls.set(call);
        if self.0.fail_protect.get() == Some(call) {
            bail!("Injected journal protection failure");
        }
        Ok(self
            .tag(plain)
            .into_iter()
            .chain(plain.iter().copied())
            .collect())
    }
    fn unprotect(&self, protected: &[u8]) -> Result<Vec<u8>> {
        if protected.len() < 8 || protected[..8] != self.tag(&protected[8..]) {
            bail!("Authentication failed");
        }
        Ok(protected[8..].to_vec())
    }
    fn is_admin(&self) -> bool {
        self.0.admin.get()
    }
}

fn registry(value: u32) -> Snapshot {
    Snapshot::Registry {
        value: Some(RegistryValue::dword(value)),
    }
}

const SCHEME: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";
const OTHER_SCHEME: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";

fn power(scheme: &str, ac: u32, dc: u32) -> Snapshot {
    Snapshot::PowerValue {
        value: crate::power::PowerValue {
            scheme: scheme.into(),
            ac,
            dc,
        },
    }
}

fn power_tweak(id: &'static str, setting: &'static str, ac: u32) -> Tweak {
    Tweak {
        operation: Operation::PowerValue {
            subgroup: crate::power::SUB_PROCESSOR,
            setting,
            ac,
        },
        ..tweak(id)
    }
}

fn tweak(id: &'static str) -> Tweak {
    Tweak {
        id,
        name: id,
        category: Category::Desktop,
        description: "Test preference",
        caution: "",
        risk: Risk::Normal,
        admin: false,
        restart: false,
        source: "Test fixture",
        operation: Operation::Registry {
            hive: Hive::User,
            key: "Software\\NightOwlTest",
            name: id,
            value: RegistryValue::dword(1),
        },
    }
}

fn setup() -> (Directory, Fake, Engine<Fake>) {
    let directory = Directory::new();
    let fake = Fake::new(&directory);
    let engine = Engine::new(
        fake.clone(),
        vec![tweak("a"), tweak("b"), tweak("c")],
        directory.0.clone(),
    );
    (directory, fake, engine)
}

#[test]
fn exact_originals_are_saved_before_mutations_and_restored_once() {
    let (_directory, fake, engine) = setup();
    let original = Snapshot::Registry {
        value: Some(RegistryValue {
            kind: 4,
            bytes: vec![0xff, 0, 0x81, 0],
        }),
    };
    fake.set("a", original.clone());
    fake.set("b", Snapshot::Registry { value: None });
    fake.0.expected_entries.set(2);
    let rows = engine.plan(&["a", "b"]).unwrap();
    assert_eq!(engine.apply(&rows).unwrap(), 2);
    assert_eq!(fake.journal()["entries"].as_array().unwrap().len(), 2);
    assert!(engine.has_pending().unwrap());
    assert_eq!(engine.restore().unwrap(), 2);
    assert_eq!(fake.value("a"), original);
    assert_eq!(fake.value("b"), Snapshot::Registry { value: None });
    assert_eq!(engine.restore().unwrap(), 0);
    assert!(!engine.has_pending().unwrap());
}

#[test]
fn rollback_never_writes_an_untouched_pending_entry_even_if_external_state_matches_desired() {
    let (_directory, fake, engine) = setup();
    let rows = engine.plan(&["a", "b", "c"]).unwrap();
    fake.fault(2, Fault::Before);
    *fake.0.pending_external_edit.borrow_mut() = Some(("c", registry(1)));
    assert!(engine.apply(&rows).is_err());
    assert_eq!(fake.value("a"), registry(10));
    assert_eq!(fake.value("b"), registry(20));
    assert_eq!(fake.value("c"), registry(1));
    assert!(!fake.0.writes.borrow().iter().any(|id| id == "c"));
    assert_eq!(engine.restore().unwrap(), 0);
    assert!(!engine.has_pending().unwrap());
}

#[test]
fn restore_retry_skips_completed_entries_and_preserves_later_external_edits() {
    let (_directory, fake, engine) = setup();
    engine.apply(&engine.plan(&["a", "b"]).unwrap()).unwrap();
    fake.fault(4, Fault::Before);
    assert!(engine.restore().is_err());
    assert_eq!(fake.value("b"), registry(20));
    fake.set("b", registry(999));
    assert_eq!(engine.restore().unwrap(), 1);
    assert_eq!(fake.value("a"), registry(10));
    assert_eq!(fake.value("b"), registry(999));
    assert!(!engine.has_pending().unwrap());
}

#[test]
fn stale_preview_rejects_the_entire_batch_before_any_write() {
    let (directory, fake, engine) = setup();
    let rows = engine.plan(&["a", "b"]).unwrap();
    fake.set("b", registry(99));
    assert!(engine.apply(&rows).is_err());
    assert!(fake.0.writes.borrow().is_empty());
    assert!(!directory.0.join("recovery.dpapi").exists());
}

#[test]
fn forged_rows_and_duplicate_or_unknown_ids_are_rejected() {
    let (_directory, fake, engine) = setup();
    assert!(engine.plan(&["unknown"]).is_err());
    assert!(engine.plan(&["a", "a"]).is_err());
    let mut rows = engine.plan(&["a"]).unwrap();
    rows[0].tweak.operation = Operation::Registry {
        hive: Hive::Machine,
        key: "Danger",
        name: "Other",
        value: RegistryValue::dword(1),
    };
    assert!(engine.apply(&rows).is_err());
    let mut rows = engine.plan(&["a"]).unwrap();
    rows[0].after = Some(registry(999));
    assert!(engine.apply(&rows).is_err());
    assert!(fake.0.writes.borrow().is_empty());
}

#[test]
fn tampered_protected_bytes_are_rejected_before_reading_or_writing_settings() {
    let (directory, fake, engine) = setup();
    engine.apply(&engine.plan(&["a"]).unwrap()).unwrap();
    let path = directory.0.join("recovery.dpapi");
    let mut bytes = fs::read(&path).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    fs::write(path, bytes).unwrap();
    assert!(engine.restore().is_err());
    assert!(engine.has_pending().is_err());
    assert_eq!(fake.0.writes.borrow().len(), 1);
    assert_eq!(fake.value("a"), registry(1));
}

#[test]
fn authenticated_but_foreign_or_malformed_journals_are_rejected() {
    let (_directory, fake, engine) = setup();
    engine.apply(&engine.plan(&["a"]).unwrap()).unwrap();
    let good = fake.journal();
    for field in ["identity", "id", "target", "unknown"] {
        let mut journal = good.clone();
        match field {
            "identity" => journal["identity"] = "foreign".into(),
            "id" => journal["entries"][0]["id"] = "unknown".into(),
            "target" => journal["entries"][0]["target"]["key"] = "Danger".into(),
            _ => journal["surprise"] = true.into(),
        }
        fake.replace_journal(&journal);
        assert!(engine.restore().is_err(), "accepted {field}");
    }
    assert_eq!(fake.0.writes.borrow().len(), 1);
}

#[test]
fn failed_write_and_failed_or_wrong_readback_roll_back() {
    for fault in [Fault::Before, Fault::After, Fault::Ignore, Fault::Readback] {
        let (_directory, fake, engine) = setup();
        let rows = engine.plan(&["a"]).unwrap();
        fake.fault(1, fault);
        assert!(engine.apply(&rows).is_err());
        assert_eq!(fake.value("a"), registry(10));
        assert!(!engine.has_pending().unwrap());
    }
}

#[test]
fn failed_rollback_keeps_originals_for_a_later_retry() {
    let (_directory, fake, engine) = setup();
    let rows = engine.plan(&["a"]).unwrap();
    fake.fault(1, Fault::After);
    fake.fault(2, Fault::Before);
    assert!(engine.apply(&rows).is_err());
    assert!(engine.has_pending().unwrap());
    assert_eq!(engine.restore().unwrap(), 1);
    assert_eq!(fake.value("a"), registry(10));
}

#[test]
fn external_edits_are_reported_as_restore_conflicts() {
    let (_directory, fake, engine) = setup();
    engine.apply(&engine.plan(&["a"]).unwrap()).unwrap();
    fake.set("a", registry(999));
    assert!(engine.restore().is_err());
    assert_eq!(fake.value("a"), registry(999));
    assert!(engine.has_pending().unwrap());
    fake.set("a", registry(1));
    assert_eq!(engine.restore().unwrap(), 1);
}

#[test]
fn repeated_apply_and_noop_plans_never_replace_originals() {
    let (directory, fake, engine) = setup();
    let rows = engine.plan(&["a"]).unwrap();
    engine.apply(&rows).unwrap();
    let original_backup = fs::read(directory.0.join("recovery.dpapi")).unwrap();
    assert!(engine.apply(&rows).is_err());
    let rows = engine.plan(&["a"]).unwrap();
    assert_eq!(rows[0].status, PlanStatus::AlreadySet);
    assert_eq!(engine.apply(&rows).unwrap(), 0);
    assert_eq!(
        fs::read(directory.0.join("recovery.dpapi")).unwrap(),
        original_backup
    );
    assert_eq!(engine.restore().unwrap(), 1);
    assert_eq!(fake.value("a"), registry(10));
}

#[test]
fn unavailable_admin_settings_are_never_written() {
    let (directory, fake, _engine) = setup();
    fake.0.admin.set(false);
    let mut admin = tweak("a");
    admin.admin = true;
    let engine = Engine::new(fake.clone(), vec![admin], directory.0.clone());
    let rows = engine.plan(&["a"]).unwrap();
    assert!(matches!(rows[0].status, PlanStatus::Unavailable(_)));
    assert_eq!(engine.apply(&rows).unwrap(), 0);
    assert!(fake.0.writes.borrow().is_empty());
}

#[test]
fn disabled_running_service_is_unavailable_without_any_write() {
    let (directory, fake, _) = setup();
    let mut service = tweak("a");
    service.operation = Operation::Service {
        name: "TestService",
        startup: 4,
        stop: true,
    };
    let original = Snapshot::Service {
        startup: 4,
        running: true,
    };
    fake.set("a", original.clone());
    let engine = Engine::new(fake.clone(), vec![service], directory.0.clone());
    let rows = engine.plan(&["a"]).unwrap();
    assert!(matches!(rows[0].status, PlanStatus::Unavailable(_)));
    assert_eq!(engine.apply(&rows).unwrap(), 0);
    assert_eq!(fake.value("a"), original);
    assert!(fake.0.writes.borrow().is_empty());
    assert!(!directory.0.join(JOURNAL).exists());
    let mut forged = rows;
    forged[0].status = PlanStatus::Change;
    forged[0].before = Some(original);
    forged[0].after = Some(Snapshot::Service {
        startup: 4,
        running: false,
    });
    assert!(engine.apply(&forged).is_err());
    assert!(fake.0.writes.borrow().is_empty());
}

#[test]
fn removed_browser_component_blocks_new_apply_but_not_original_restoration() {
    let (_directory, fake, engine) = setup();
    engine.apply(&engine.plan(&["a"]).unwrap()).unwrap();
    fake.0.unavailable.borrow_mut().insert("a".into());
    let rows = engine.plan(&["a"]).unwrap();
    assert!(matches!(rows[0].status, PlanStatus::Unavailable(_)));
    assert_eq!(engine.apply(&rows).unwrap(), 0);
    assert_eq!(engine.restore().unwrap(), 1);
    assert_eq!(fake.value("a"), registry(10));
    assert!(!engine.has_pending().unwrap());
}

#[test]
fn component_removal_after_preview_rejects_entire_apply_before_writes() {
    let (_directory, fake, engine) = setup();
    let rows = engine.plan(&["a", "b"]).unwrap();
    fake.0.unavailable.borrow_mut().insert("b".into());
    assert!(engine.apply(&rows).is_err());
    assert!(fake.0.writes.borrow().is_empty());
}

#[test]
fn mixed_available_and_unavailable_rows_apply_only_supported_settings() {
    let (_directory, fake, engine) = setup();
    fake.0.unavailable.borrow_mut().insert("b".into());
    let rows = engine.plan(&["a", "b"]).unwrap();
    assert!(matches!(rows[1].status, PlanStatus::Unavailable(_)));
    assert_eq!(engine.apply(&rows).unwrap(), 1);
    assert_eq!(fake.value("a"), registry(1));
    assert_eq!(fake.value("b"), registry(20));
    assert_eq!(&*fake.0.writes.borrow(), &["a"]);
    assert_eq!(engine.restore().unwrap(), 1);
}

#[test]
fn changed_availability_or_forged_status_rejects_whole_batch() {
    let (_directory, fake, engine) = setup();
    fake.0.unavailable.borrow_mut().insert("b".into());
    let unavailable = engine.plan(&["a", "b"]).unwrap();
    fake.0.unavailable.borrow_mut().clear();
    assert!(engine.apply(&unavailable).is_err());
    let mut forged = engine.plan(&["a", "b"]).unwrap();
    forged[1].status = PlanStatus::Unavailable("forged".into());
    forged[1].before = None;
    forged[1].after = None;
    assert!(engine.apply(&forged).is_err());
    fake.0.unavailable.borrow_mut().insert("b".into());
    let mut forged = engine.plan(&["a", "b"]).unwrap();
    forged[1].status = PlanStatus::Change;
    assert!(engine.apply(&forged).is_err());
    let mut forged = engine.plan(&["a", "b"]).unwrap();
    forged[1].before = Some(registry(20));
    forged[1].after = Some(registry(1));
    assert!(engine.apply(&forged).is_err());
    let mut forged = engine.plan(&["a", "b"]).unwrap();
    forged[1].tweak.admin = true;
    assert!(engine.apply(&forged).is_err());
    assert!(fake.0.writes.borrow().is_empty());
}

#[test]
fn stale_supported_row_still_rejects_a_batch_with_unavailable_rows() {
    let (_directory, fake, engine) = setup();
    fake.0.unavailable.borrow_mut().insert("b".into());
    let rows = engine.plan(&["a", "b", "c"]).unwrap();
    fake.set("c", registry(999));
    assert!(engine.apply(&rows).is_err());
    assert!(fake.0.writes.borrow().is_empty());
}

#[test]
fn power_journal_preserves_original_ac_dc_and_scheme_exactly() {
    let (directory, fake, _) = setup();
    let item = power_tweak("a", crate::power::PROCTHROTTLEMAX, 100);
    let original = power(SCHEME, 37, 19);
    fake.set("a", original.clone());
    let engine = Engine::new(fake.clone(), vec![item], directory.0.clone());
    assert_eq!(engine.apply(&engine.plan(&["a"]).unwrap()).unwrap(), 1);
    assert_eq!(fake.value("a"), power(SCHEME, 100, 19));
    assert_eq!(
        fake.journal()["entries"][0]["before"],
        serde_json::to_value(&original).unwrap()
    );
    assert_eq!(engine.restore().unwrap(), 1);
    assert_eq!(fake.value("a"), original);
}

#[test]
fn power_scheme_changes_conflict_on_apply_and_restore() {
    let (directory, fake, _) = setup();
    let engine = Engine::new(
        fake.clone(),
        vec![power_tweak("a", crate::power::PROCTHROTTLEMAX, 100)],
        directory.0.clone(),
    );
    fake.set("a", power(SCHEME, 37, 19));
    let rows = engine.plan(&["a"]).unwrap();
    fake.set("a", power(OTHER_SCHEME, 37, 19));
    assert!(engine.apply(&rows).is_err());
    assert!(fake.0.writes.borrow().is_empty());
    fake.set("a", power(SCHEME, 37, 19));
    engine.apply(&engine.plan(&["a"]).unwrap()).unwrap();
    fake.set("a", power(OTHER_SCHEME, 100, 19));
    assert!(engine.restore().is_err());
    assert_eq!(fake.0.writes.borrow().len(), 1);
    fake.set("a", power(SCHEME, 100, 19));
    assert_eq!(engine.restore().unwrap(), 1);
    assert_eq!(fake.value("a"), power(SCHEME, 37, 19));
}

#[test]
fn minimum_processor_alternatives_are_exclusive_in_plan_apply_and_journal() {
    let (directory, fake, _) = setup();
    let lower = power_tweak("a", crate::power::PROCTHROTTLEMIN, 5);
    let higher = power_tweak("b", crate::power::PROCTHROTTLEMIN, 100);
    fake.set("a", power(SCHEME, 37, 19));
    fake.set("b", power(SCHEME, 37, 19));
    let engine = Engine::new(
        fake.clone(),
        vec![lower.clone(), higher.clone()],
        directory.0.clone(),
    );
    assert!(engine.plan(&["a", "b"]).is_err());
    let mut rows = engine.plan(&["a"]).unwrap();
    rows.extend(engine.plan(&["b"]).unwrap());
    assert!(engine.apply(&rows).is_err());
    let journal = Journal {
        version: 1,
        identity: fake.identity().unwrap(),
        entries: vec![
            Entry {
                id: "a".into(),
                target: Target::of(&lower),
                before: power(SCHEME, 37, 19),
                after: power(SCHEME, 5, 19),
                progress: Progress::Applied,
            },
            Entry {
                id: "b".into(),
                target: Target::of(&higher),
                before: power(SCHEME, 37, 19),
                after: power(SCHEME, 100, 19),
                progress: Progress::Applied,
            },
        ],
    };
    fake.replace_journal(&serde_json::to_value(journal).unwrap());
    assert!(engine.restore().is_err());
    assert!(fake.0.writes.borrow().is_empty());
}

#[test]
fn power_plan_and_value_cannot_be_combined_in_any_entry_point() {
    let (directory, fake, _) = setup();
    let value = power_tweak("a", crate::power::PROCTHROTTLEMAX, 100);
    let plan = Tweak {
        operation: Operation::PowerPlan { guid: OTHER_SCHEME },
        ..tweak("b")
    };
    fake.set("a", power(SCHEME, 37, 19));
    fake.set(
        "b",
        Snapshot::PowerPlan {
            guid: SCHEME.into(),
        },
    );
    let engine = Engine::new(
        fake.clone(),
        vec![value.clone(), plan.clone()],
        directory.0.clone(),
    );
    assert!(engine.plan(&["a", "b"]).is_err());
    let mut rows = engine.plan(&["a"]).unwrap();
    rows.extend(engine.plan(&["b"]).unwrap());
    assert!(engine.apply(&rows).is_err());
    let journal = Journal {
        version: 1,
        identity: fake.identity().unwrap(),
        entries: vec![
            Entry {
                id: "a".into(),
                target: Target::of(&value),
                before: power(SCHEME, 37, 19),
                after: power(SCHEME, 100, 19),
                progress: Progress::Applied,
            },
            Entry {
                id: "b".into(),
                target: Target::of(&plan),
                before: Snapshot::PowerPlan {
                    guid: SCHEME.into(),
                },
                after: Snapshot::PowerPlan {
                    guid: OTHER_SCHEME.into(),
                },
                progress: Progress::Applied,
            },
        ],
    };
    fake.replace_journal(&serde_json::to_value(journal).unwrap());
    assert!(engine.restore().is_err());
    assert!(fake.0.writes.borrow().is_empty());
}

#[test]
fn forged_power_targets_and_changes_to_dc_or_scheme_are_rejected() {
    let (directory, fake, _) = setup();
    fake.set("a", power(SCHEME, 37, 19));
    let engine = Engine::new(
        fake.clone(),
        vec![power_tweak("a", crate::power::PROCTHROTTLEMAX, 100)],
        directory.0.clone(),
    );
    for (scheme, dc) in [(SCHEME, 20), (OTHER_SCHEME, 19), ("invalid", 19)] {
        let mut rows = engine.plan(&["a"]).unwrap();
        rows[0].after = Some(power(scheme, 100, dc));
        assert!(engine.apply(&rows).is_err());
    }
    let mut rows = engine.plan(&["a"]).unwrap();
    rows[0].tweak.operation = Operation::PowerValue {
        subgroup: crate::power::SUB_USB,
        setting: crate::power::USBSELECTIVE,
        ac: 0,
    };
    assert!(engine.apply(&rows).is_err());
    assert!(fake.0.writes.borrow().is_empty());
    engine.apply(&engine.plan(&["a"]).unwrap()).unwrap();
    let good = fake.journal();
    for field in ["invalid", "scheme", "dc", "target"] {
        let mut journal = good.clone();
        match field {
            "invalid" => journal["entries"][0]["before"]["value"]["scheme"] = "invalid".into(),
            "scheme" => journal["entries"][0]["after"]["value"]["scheme"] = OTHER_SCHEME.into(),
            "dc" => journal["entries"][0]["after"]["value"]["dc"] = 20.into(),
            _ => journal["entries"][0]["target"]["setting"] = crate::power::PROCTHROTTLEMIN.into(),
        }
        fake.replace_journal(&journal);
        assert!(engine.restore().is_err(), "accepted {field}");
    }
    assert_eq!(fake.0.writes.borrow().len(), 1);
}

#[test]
fn partial_power_apply_and_restore_keep_originals_recoverable() {
    let (directory, fake, _) = setup();
    fake.set("a", power(SCHEME, 37, 19));
    let catalog = vec![power_tweak("a", crate::power::PROCTHROTTLEMAX, 100)];
    let engine = Engine::new(fake.clone(), catalog.clone(), directory.0.clone());
    fake.fault(1, Fault::PartialPower);
    fake.fault(2, Fault::Before);
    assert!(engine.apply(&engine.plan(&["a"]).unwrap()).is_err());
    assert!(engine.has_pending().unwrap());
    assert_eq!(fake.value("a"), power(SCHEME, 100, 19));
    fake.fault(3, Fault::PartialPower);
    assert!(engine.restore().is_err());
    assert_eq!(fake.value("a"), power(SCHEME, 37, 19));
    drop(engine);
    let count = fake.0.writes.borrow().len();
    let engine = Engine::new(fake.clone(), catalog, directory.0.clone());
    assert_eq!(engine.restore().unwrap(), 1);
    assert_eq!(fake.0.writes.borrow().len(), count);
    assert!(!engine.has_pending().unwrap());
}

#[test]
fn attempted_power_writes_do_not_own_external_battery_changes() {
    let (directory, fake, _) = setup();
    fake.set("a", power(SCHEME, 37, 19));
    let engine = Engine::new(
        fake.clone(),
        vec![power_tweak("a", crate::power::PROCTHROTTLEMAX, 100)],
        directory.0.clone(),
    );
    fake.fault(1, Fault::PartialPower);
    fake.fault(2, Fault::Before);
    assert!(engine.apply(&engine.plan(&["a"]).unwrap()).is_err());
    fake.set("a", power(SCHEME, 100, 99));
    let count = fake.0.writes.borrow().len();
    assert!(engine.restore().is_err());
    assert_eq!(fake.0.writes.borrow().len(), count);
    assert_eq!(fake.value("a"), power(SCHEME, 100, 99));
}

#[test]
fn external_power_edits_during_failed_write_keep_a_durable_conflict_journal() {
    for (ac, dc) in [(100, 99), (66, 19)] {
        let (directory, fake, _) = setup();
        let original = power(SCHEME, 37, 19);
        fake.set("a", original.clone());
        let catalog = vec![power_tweak("a", crate::power::PROCTHROTTLEMAX, 100)];
        let engine = Engine::new(fake.clone(), catalog.clone(), directory.0.clone());
        fake.fault(1, Fault::ExternalPower { ac, dc });
        let error = engine.apply(&engine.plan(&["a"]).unwrap()).unwrap_err();
        assert!(format!("{error:#}").contains("recovery remains outstanding"));
        assert_eq!(fake.value("a"), power(SCHEME, ac, dc));
        assert_eq!(fake.0.writes.borrow().len(), 1);
        assert_eq!(
            fake.journal()["entries"][0]["before"],
            serde_json::to_value(original).unwrap()
        );
        assert_eq!(fake.journal()["entries"][0]["progress"], "Attempted");
        drop(engine);
        let engine = Engine::new(fake.clone(), catalog, directory.0.clone());
        assert!(engine.has_pending().unwrap());
        assert!(engine.restore().is_err());
        assert_eq!(fake.value("a"), power(SCHEME, ac, dc));
        assert_eq!(fake.0.writes.borrow().len(), 1);
    }
}

#[test]
fn exclusive_file_lock_blocks_every_engine_operation() {
    let (directory, _fake, engine) = setup();
    engine.has_pending().unwrap();
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .open(directory.0.join("recovery.lock"))
        .unwrap();
    FileExt::try_lock_exclusive(&lock).unwrap();
    assert!(engine.plan(&["a"]).is_err());
    assert!(engine.apply(&[]).is_err());
    assert!(engine.restore().is_err());
    assert!(engine.has_pending().is_err());
    FileExt::unlock(&lock).unwrap();
    assert!(!engine.has_pending().unwrap());
}

#[test]
fn oversized_backup_is_rejected_without_allocation_or_mutation() {
    let (directory, fake, engine) = setup();
    let file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(directory.0.join("recovery.dpapi"))
        .unwrap();
    file.set_len(32 * 1024 * 1024).unwrap();
    assert!(engine.restore().is_err());
    assert!(fake.0.writes.borrow().is_empty());
}

#[test]
fn journal_protection_or_attempted_marker_failure_prevents_setting_writes() {
    for call in [1, 2] {
        let (_directory, fake, engine) = setup();
        let rows = engine.plan(&["a"]).unwrap();
        fake.0.fail_protect.set(Some(call));
        assert!(engine.apply(&rows).is_err());
        assert!(fake.0.writes.borrow().is_empty());
        assert_eq!(fake.value("a"), registry(10));
    }
}

#[test]
fn applied_marker_failure_restores_the_attempted_mutation() {
    let (_directory, fake, engine) = setup();
    let rows = engine.plan(&["a"]).unwrap();
    fake.0.fail_protect.set(Some(3));
    assert!(engine.apply(&rows).is_err());
    assert_eq!(fake.value("a"), registry(10));
    assert!(!engine.has_pending().unwrap());
}

#[test]
fn interrupted_service_restore_can_retry_a_known_partial_transition() {
    let (directory, fake, _) = setup();
    let mut service = tweak("a");
    service.operation = Operation::Service {
        name: "TestService",
        startup: 3,
        stop: true,
    };
    fake.set(
        "a",
        Snapshot::Service {
            startup: 2,
            running: true,
        },
    );
    let engine = Engine::new(fake.clone(), vec![service], directory.0.clone());
    engine.apply(&engine.plan(&["a"]).unwrap()).unwrap();
    fake.fault(2, Fault::PartialService);
    assert!(engine.restore().is_err());
    assert_eq!(
        fake.value("a"),
        Snapshot::Service {
            startup: 2,
            running: false
        }
    );
    assert_eq!(engine.restore().unwrap(), 1);
    assert_eq!(
        fake.value("a"),
        Snapshot::Service {
            startup: 2,
            running: true
        }
    );
}

#[test]
fn catalog_alternatives_are_allowed_but_overlapping_selections_are_rejected() {
    let (directory, fake, _) = setup();
    let mut alternate = tweak("b");
    alternate.operation = tweak("a").operation;
    let engine = Engine::new(fake, vec![tweak("a"), alternate], directory.0.clone());
    assert_eq!(engine.plan(&["a"]).unwrap().len(), 1);
    assert!(engine.plan(&["a", "b"]).is_err());
}

#[test]
fn partially_external_service_edits_are_conflicts_before_restoration_starts() {
    let (directory, fake, _) = setup();
    let mut service = tweak("a");
    service.operation = Operation::Service {
        name: "TestService",
        startup: 3,
        stop: true,
    };
    fake.set(
        "a",
        Snapshot::Service {
            startup: 2,
            running: true,
        },
    );
    let engine = Engine::new(fake.clone(), vec![service], directory.0.clone());
    engine.apply(&engine.plan(&["a"]).unwrap()).unwrap();
    fake.set(
        "a",
        Snapshot::Service {
            startup: 2,
            running: false,
        },
    );
    assert!(engine.restore().is_err());
    assert_eq!(fake.0.writes.borrow().len(), 1);
}

#[test]
fn a_fresh_engine_recovers_only_durable_outstanding_entries() {
    let (directory, fake, engine) = setup();
    fake.fault(2, Fault::After);
    fake.fault(3, Fault::Before);
    assert!(engine
        .apply(&engine.plan(&["a", "b", "c"]).unwrap())
        .is_err());
    drop(engine);
    fake.set("a", registry(999));
    fake.set("c", registry(1));
    let engine = Engine::new(
        fake.clone(),
        vec![tweak("a"), tweak("b"), tweak("c")],
        directory.0.clone(),
    );
    assert_eq!(engine.restore().unwrap(), 1);
    assert_eq!(fake.value("a"), registry(999));
    assert_eq!(fake.value("b"), registry(20));
    assert_eq!(fake.value("c"), registry(1));
}

#[test]
fn a_failed_restored_marker_is_retried_without_rewriting_the_original() {
    let (directory, fake, engine) = setup();
    engine.apply(&engine.plan(&["a"]).unwrap()).unwrap();
    let call = fake.0.protect_calls.get();
    fake.0.fail_protect.set(Some(call + 2));
    assert!(engine.restore().is_err());
    let count = fake.0.writes.borrow().len();
    assert_eq!(fake.value("a"), registry(10));
    drop(engine);
    let engine = Engine::new(
        fake.clone(),
        vec![tweak("a"), tweak("b"), tweak("c")],
        directory.0.clone(),
    );
    assert_eq!(engine.restore().unwrap(), 1);
    assert_eq!(fake.0.writes.borrow().len(), count);
    assert!(!engine.has_pending().unwrap());
}

#[test]
fn hard_linked_journals_are_rejected() {
    let (directory, fake, engine) = setup();
    engine.apply(&engine.plan(&["a"]).unwrap()).unwrap();
    let other = Directory::new();
    fs::hard_link(
        directory.0.join("recovery.dpapi"),
        other.0.join("backup-link"),
    )
    .unwrap();
    assert!(engine.restore().is_err());
    assert_eq!(fake.0.writes.borrow().len(), 1);
}

#[cfg(unix)]
#[test]
fn linked_journals_are_never_followed() {
    let (directory, fake, engine) = setup();
    let other = Directory::new();
    let path = other.0.join("original");
    fs::write(&path, b"untouched").unwrap();
    std::os::unix::fs::symlink(&path, directory.0.join("recovery.dpapi")).unwrap();
    assert!(engine.restore().is_err());
    assert_eq!(fs::read(path).unwrap(), b"untouched");
    assert!(fake.0.writes.borrow().is_empty());
}
