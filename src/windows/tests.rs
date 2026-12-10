use super::*;
use crate::model::{Hive, RegistryValue};

#[test]
fn dpapi_roundtrip_is_authenticated_and_bound_to_the_current_user() {
    let backend = NativeBackend::new().unwrap();
    let plain = br#"{"recovery":"private-originals"}"#;
    let encrypted = backend.protect(plain).unwrap();
    assert_ne!(encrypted, plain);
    assert!(!encrypted.windows(plain.len()).any(|part| part == plain));
    assert_eq!(backend.unprotect(&encrypted).unwrap(), plain);
    for index in [0, encrypted.len() / 2, encrypted.len() - 1] {
        let mut altered = encrypted.clone();
        altered[index] ^= 0x80;
        assert!(backend.unprotect(&altered).is_err());
    }
    assert!(backend
        .unprotect(&encrypted[..encrypted.len() / 2])
        .is_err());
    assert!(backend.identity().unwrap().starts_with("S-1-"));
}

#[test]
fn registry_disposable_key_preserves_raw_bytes_and_deletes_only_the_value() {
    let key = format!("Software\\NightOwl\\NativeTest-{}", std::process::id());
    let name = "RawValue";
    let value = RegistryValue {
        kind: 3,
        bytes: vec![0, 255, 3, 0, 129],
    };
    assert_eq!(
        read_registry(Hive::User, &key, name).unwrap(),
        Snapshot::Registry { value: None }
    );
    write_registry(Hive::User, &key, name, &Some(value.clone())).unwrap();
    write_registry(
        Hive::User,
        &key,
        "UnrelatedValue",
        &Some(RegistryValue::dword(42)),
    )
    .unwrap();
    assert_eq!(
        read_registry(Hive::User, &key, name).unwrap(),
        Snapshot::Registry { value: Some(value) }
    );
    write_registry(Hive::User, &key, name, &None).unwrap();
    assert_eq!(
        read_registry(Hive::User, &key, name).unwrap(),
        Snapshot::Registry { value: None }
    );
    assert_eq!(
        read_registry(Hive::User, &key, "UnrelatedValue").unwrap(),
        Snapshot::Registry {
            value: Some(RegistryValue::dword(42))
        }
    );
    write_registry(Hive::User, &key, "UnrelatedValue", &None).unwrap();
    let user = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    assert!(user.open_subkey(&key).is_ok());
    user.delete_subkey(&key).unwrap();
}

#[test]
fn guid_extraction_does_not_depend_on_windows_language() {
    let expected = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";
    let text = format!("電源設定 {expected} (Höchstleistung) *\r\n");
    assert_eq!(parse_guids(text.as_bytes()), vec![expected]);
    let utf16: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert_eq!(parse_guids(&utf16), vec![expected]);
    assert!(parse_guids(b"12345678-1234-1234-1234-12345678901Z").is_empty());
    assert!(parse_guids(b"a12345678-1234-1234-1234-1234567890123").is_empty());
}

#[test]
fn unknown_native_targets_are_rejected() {
    use crate::model::{Category, Operation, Risk};
    let backend = NativeBackend::new().unwrap();
    let tweak = Tweak {
        id: "not-in-catalog",
        name: "Unknown",
        category: Category::Background,
        description: "",
        caution: "",
        risk: Risk::Advanced,
        admin: true,
        restart: false,
        source: "",
        operation: Operation::Service {
            name: "WinDefend",
            startup: 4,
            stop: true,
        },
    };
    assert!(backend.read(&tweak).is_err());
    assert!(backend
        .write(
            &tweak,
            &Snapshot::Service {
                startup: 4,
                running: false
            }
        )
        .is_err());
}

#[test]
fn power_targets_must_match_the_compiled_allowlist_before_native_calls() {
    let catalog = crate::catalog::all();
    let known = catalog
        .iter()
        .find(|tweak| tweak.id == "cpu-max-100")
        .unwrap()
        .clone();
    let backend = NativeBackend {
        identity: "test".into(),
        powercfg: PathBuf::new(),
        catalog,
        build: 22631,
    };
    backend.authorize(&known).unwrap();
    for operation in [
        Operation::PowerValue {
            subgroup: crate::power::SUB_USB,
            setting: crate::power::USBSELECTIVE,
            ac: 100,
        },
        Operation::PowerValue {
            subgroup: crate::power::SUB_PROCESSOR,
            setting: crate::power::PROCTHROTTLEMIN,
            ac: 100,
        },
        Operation::PowerValue {
            subgroup: crate::power::SUB_PROCESSOR,
            setting: crate::power::PROCTHROTTLEMAX,
            ac: 99,
        },
    ] {
        let mut forged = known.clone();
        forged.operation = operation;
        assert!(backend.read(&forged).is_err());
        let state = Snapshot::PowerValue {
            value: crate::power::PowerValue {
                scheme: "381b4222-f694-41f0-9685-ff5bb260df2e".into(),
                ac: 100,
                dc: 19,
            },
        };
        assert!(backend.write(&forged, &state).is_err());
    }
    assert!(backend
        .write(&known, &Snapshot::Registry { value: None })
        .is_err());
}

#[test]
fn applicability_build_gate_does_not_block_authorized_registry_recovery_reads() {
    let catalog = crate::catalog::all();
    let tweak = catalog
        .iter()
        .find(|tweak| tweak.id == "widgets-off")
        .unwrap()
        .clone();
    let backend = NativeBackend {
        identity: "test".into(),
        powercfg: PathBuf::new(),
        catalog,
        build: 17763,
    };
    assert!(backend.check_applicability(&tweak).is_err());
    backend.authorize(&tweak).unwrap();
    assert!(matches!(
        backend.read(&tweak).unwrap(),
        Snapshot::Registry { .. }
    ));
}

#[test]
fn disabled_running_service_requests_fail_before_opening_any_service() {
    let error = write_service("NightOwl-Nonexistent-410dcc00", SERVICE_DISABLED, true).unwrap_err();
    assert!(error.to_string().contains("Disabled but running"));
}

#[test]
fn missing_service_is_explicitly_unavailable() {
    assert!(Service::open("NightOwl-Nonexistent-410dcc00", SERVICE_QUERY_CONFIG).is_err());
}

#[test]
fn component_gates_apply_only_to_their_own_settings() {
    assert_eq!(
        required_browser("SOFTWARE\\Policies\\Microsoft\\Edge\\Recommended").map(|entry| entry.0),
        Some("Microsoft Edge")
    );
    assert_eq!(
        required_browser("Software\\Policies\\Google\\Chrome").map(|entry| entry.0),
        Some("Google Chrome")
    );
    assert!(required_browser("Software\\Policies\\Microsoft\\EdgeSomethingElse").is_none());
    assert!(required_browser("Software\\Microsoft\\Windows\\CurrentVersion\\GameDVR").is_none());
    assert!(requires_windows_11("widgets-off"));
    assert!(!requires_windows_11("game-capture-off"));
}

#[test]
fn native_journal_replacement_replaces_existing_files() {
    let directory = std::env::temp_dir().join(format!("nightowl-atomic-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    secure_recovery_directory(&directory).unwrap();
    let old = directory.join("old");
    let new = directory.join("new");
    std::fs::write(&old, b"old").unwrap();
    std::fs::write(&new, b"new").unwrap();
    replace_journal(&new, &old).unwrap();
    assert_eq!(std::fs::read(&old).unwrap(), b"new");
    assert!(!new.exists());
    std::fs::remove_dir_all(directory).unwrap();
}
