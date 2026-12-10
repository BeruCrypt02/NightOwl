use super::*;
use std::cell::{Cell, RefCell};

const SCHEME: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";
const OTHER: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";

fn query(ac: &str, dc: &str) -> String {
    format!("Power Scheme GUID: {SCHEME} (Balanced)\r\n  Subgroup GUID: {SUB_PROCESSOR} (Processor power management)\r\n    Power Setting GUID: {PROCTHROTTLEMAX} (Maximum processor state)\r\n      GUID Alias: PROCTHROTTLEMAX\r\n      Minimum Possible Setting: 0x00000000\r\n      Maximum Possible Setting: 0x00000064\r\n      Possible Settings increment: 0x00000001\r\n      Possible Settings units: %\r\n    Current AC Power Setting Index: {ac}\r\n    Current DC Power Setting Index: {dc}\r\n")
}

#[test]
fn query_uses_current_indexes_not_range_or_increment() {
    assert_eq!(
        parse_query(&query("0x00000032", "0x00000019")).unwrap(),
        (50, 25)
    );
}

#[test]
fn query_is_independent_of_translated_labels() {
    let text = query("0xFFFFFFFF", "0X00000005")
        .replace("Power Scheme GUID", "Energieschema-GUID")
        .replace("Subgroup GUID", "معرّف المجموعة")
        .replace("Power Setting GUID", "GUID del ajuste")
        .replace("Current AC Power Setting Index", "Aktueller Netzbetrieb")
        .replace("Current DC Power Setting Index", "فهرس البطارية");
    assert_eq!(
        parse_query(&format!("\u{feff}{text}\n")).unwrap(),
        (u32::MAX, 5)
    );
}

#[test]
fn query_rejects_missing_trailing_indexes_and_multiple_settings() {
    let text = query("0x00000064", "0x00000005");
    for cutoff in [
        "    Current AC",
        "    Current DC",
        "      Possible Settings units",
    ] {
        assert!(parse_query(text.split(cutoff).next().unwrap()).is_err());
    }
    assert!(parse_query(&(text.clone() + &text)).is_err());
    assert!(parse_query("").is_err());
}

#[test]
fn query_rejects_malformed_and_overflowing_dwords() {
    for bad in [
        "100",
        "0x100000000",
        "0x",
        "0x-1",
        "0x0000GGGG",
        "0x64 extra",
    ] {
        assert!(parse_query(&query(bad, "0x00000005")).is_err(), "{bad}");
        assert!(parse_query(&query("0x00000064", bad)).is_err(), "{bad}");
    }
}

#[test]
fn query_handles_enumerated_usb_options_without_parsing_them_as_values() {
    let text = format!("Power Scheme GUID: {SCHEME} (Balanced)\n  Subgroup GUID: {SUB_USB} (USB settings)\n    Power Setting GUID: {USBSELECTIVE} (USB selective suspend setting)\n      Possible Setting Index: 000\n      Possible Setting Friendly Name: Disabled\n      Possible Setting Index: 001\n      Possible Setting Friendly Name: Enabled\n    Current AC Power Setting Index: 0x00000000\n    Current DC Power Setting Index: 0x00000001\n");
    assert_eq!(parse_query(&text).unwrap(), (0, 1));
    assert!(parse_query(text.split("    Current AC").next().unwrap()).is_err());
}

#[test]
fn guid_layout_and_parsing_match_windows_guid() {
    assert_eq!(std::mem::size_of::<Guid>(), 16);
    let value = Guid::parse(&SUB_PROCESSOR.to_uppercase()).unwrap();
    assert_eq!(value.to_string(), SUB_PROCESSOR);
    assert_eq!(
        value.data4,
        [0x96, 0xc1, 0x47, 0xb6, 0x0b, 0x74, 0x0d, 0x00]
    );
    for bad in [
        "SCHEME_CURRENT",
        "SUB_PROCESSOR",
        "{381b4222-f694-41f0-9685-ff5bb260df2e}",
        "381b4222-f694-41f0-9685-ff5bb260df2g",
        "é81b4222-f694-41f0-9685-ff5bb260df2",
    ] {
        assert!(Guid::parse(bad).is_err());
    }
}

struct Fake {
    active: Cell<Guid>,
    values: Cell<(u32, u32)>,
    fail: Cell<Option<&'static str>>,
    rollback_failure: Cell<bool>,
    switch_after_ac: Cell<bool>,
    edit_after_ac: Cell<Option<(u32, u32)>>,
    edit_on_activation: Cell<Option<(u32, u32)>>,
    calls: RefCell<Vec<String>>,
}

impl Fake {
    fn new() -> Self {
        Self {
            active: Cell::new(Guid::parse(SCHEME).unwrap()),
            values: Cell::new((37, 19)),
            fail: Cell::new(None),
            rollback_failure: Cell::new(false),
            switch_after_ac: Cell::new(false),
            edit_after_ac: Cell::new(None),
            edit_on_activation: Cell::new(None),
            calls: RefCell::new(Vec::new()),
        }
    }

    fn step(&self, name: &'static str, scheme: &Guid, value: u32) -> Result<()> {
        self.calls
            .borrow_mut()
            .push(format!("{name}:{scheme}:{value}"));
        if name == "ac" && value == 37 && self.rollback_failure.get() {
            bail!("simulated rollback failure");
        }
        if self.fail.get() == Some(name) {
            self.fail.set(None);
            bail!("simulated {name} failure");
        }
        Ok(())
    }
}

impl Access for Fake {
    fn active(&self) -> Result<Guid> {
        Ok(self.active.get())
    }
    fn values(&self, scheme: &Guid, _: &Guid, _: &Guid) -> Result<(u32, u32)> {
        self.step("read", scheme, 0)?;
        Ok(self.values.get())
    }
    fn set_ac(&self, scheme: &Guid, _: &Guid, _: &Guid, value: u32) -> Result<()> {
        self.step("ac", scheme, value)?;
        self.values.set((value, self.values.get().1));
        if let Some(external) = self.edit_after_ac.take() {
            self.values.set(external);
        }
        if self.switch_after_ac.replace(false) {
            self.active.set(Guid::parse(OTHER)?);
        }
        Ok(())
    }
    fn activate(&self, scheme: &Guid) -> Result<()> {
        if let Some(external) = self.edit_on_activation.take() {
            self.values.set(external);
        }
        self.step("activate", scheme, 0)
    }
}

fn apply(api: &Fake, ac: u32, dc: u32) -> Result<()> {
    write_with(
        api,
        &Guid::parse(SUB_PROCESSOR)?,
        &Guid::parse(PROCTHROTTLEMAX)?,
        &Guid::parse(SCHEME)?,
        &PowerValue {
            scheme: SCHEME.into(),
            ac,
            dc,
        },
    )
}

#[test]
fn native_boundary_changes_only_ac_and_preserves_exact_dc() {
    let api = Fake::new();
    let subgroup = Guid::parse(SUB_PROCESSOR).unwrap();
    let setting = Guid::parse(PROCTHROTTLEMAX).unwrap();
    let before = read_with(&api, &subgroup, &setting).unwrap();
    assert_eq!(
        before,
        PowerValue {
            scheme: SCHEME.into(),
            ac: 37,
            dc: 19
        }
    );
    apply(&api, 100, 19).unwrap();
    assert_eq!(api.values.get(), (100, 19));
    write_with(
        &api,
        &subgroup,
        &setting,
        &Guid::parse(SCHEME).unwrap(),
        &before,
    )
    .unwrap();
    assert_eq!(api.values.get(), (37, 19));
    assert!(api
        .calls
        .borrow()
        .iter()
        .any(|call| call.starts_with("activate:")));
}

#[test]
fn different_active_scheme_conflicts_without_any_write() {
    let api = Fake::new();
    api.active.set(Guid::parse(OTHER).unwrap());
    assert!(apply(&api, 100, 19)
        .unwrap_err()
        .to_string()
        .contains("differs"));
    assert!(api.calls.borrow().is_empty());
    assert_eq!(api.active.get().to_string(), OTHER);
}

#[test]
fn failure_to_read_existing_setting_never_creates_it() {
    let api = Fake::new();
    api.fail.set(Some("read"));
    assert!(apply(&api, 100, 19).is_err());
    assert_eq!(api.values.get(), (37, 19));
    assert_eq!(api.calls.borrow().len(), 1);
}

#[test]
fn dc_mismatch_rejects_ac_write_without_mutation() {
    let api = Fake::new();
    let error = apply(&api, 100, 5).unwrap_err();
    assert!(format!("{error:#}").contains("DC index changed externally"));
    assert_eq!(api.values.get(), (37, 19));
    assert_eq!(api.calls.borrow().len(), 1);
}

#[test]
fn ac_failure_does_not_write_dc_or_activate() {
    let api = Fake::new();
    api.fail.set(Some("ac"));
    assert!(apply(&api, 100, 19).is_err());
    assert_eq!(api.values.get(), (37, 19));
    assert!(!api
        .calls
        .borrow()
        .iter()
        .any(|call| call.starts_with("dc:") || call.starts_with("activate:")));
}

#[test]
fn rollback_failure_is_reported_alongside_original_error() {
    let api = Fake::new();
    api.fail.set(Some("activate"));
    api.rollback_failure.set(true);
    let error = format!("{:#}", apply(&api, 100, 19).unwrap_err());
    assert!(error.contains("simulated activate failure"));
    assert!(error.contains("rollback incomplete"));
    assert!(error.contains("simulated rollback failure"));
    assert_eq!(api.values.get(), (100, 19));
}

#[test]
fn activation_failure_restores_ac_without_writing_dc() {
    let api = Fake::new();
    api.fail.set(Some("activate"));
    assert!(apply(&api, 100, 19).is_err());
    assert_eq!(api.values.get(), (37, 19));
    assert_eq!(
        api.calls
            .borrow()
            .iter()
            .filter(|call| call.starts_with("activate:"))
            .count(),
        2
    );
}

#[test]
fn plan_switch_during_write_rolls_back_original_without_switching_back() {
    let api = Fake::new();
    api.switch_after_ac.set(true);
    assert!(apply(&api, 100, 19).is_err());
    assert_eq!(api.values.get(), (37, 19));
    assert_eq!(api.active.get().to_string(), OTHER);
    assert!(!api
        .calls
        .borrow()
        .iter()
        .any(|call| call.starts_with("activate:") || call.starts_with("dc:")));
    assert!(api.calls.borrow().iter().all(|call| call.contains(SCHEME)));
}

#[test]
fn already_set_value_does_not_write_or_reactivate() {
    let api = Fake::new();
    apply(&api, 37, 19).unwrap();
    assert_eq!(api.calls.borrow().len(), 1);
}

#[test]
fn external_dc_edit_after_ac_is_never_overwritten() {
    let api = Fake::new();
    api.edit_after_ac.set(Some((100, 99)));
    assert!(apply(&api, 100, 19).is_err());
    assert_eq!(api.values.get(), (100, 99));
    assert!(!api
        .calls
        .borrow()
        .iter()
        .any(|call| call.starts_with("dc:")));
}

#[test]
fn external_ac_edit_on_failure_is_never_overwritten_by_rollback() {
    let api = Fake::new();
    api.edit_on_activation.set(Some((66, 19)));
    api.fail.set(Some("activate"));
    assert!(apply(&api, 100, 19).is_err());
    assert_eq!(api.values.get(), (66, 19));
    assert!(!api
        .calls
        .borrow()
        .iter()
        .any(|call| call == &format!("ac:{SCHEME}:37")));
}

#[test]
fn snapshot_roundtrips_with_exact_scheme_and_dc() {
    let value = PowerValue {
        scheme: SCHEME.into(),
        ac: 100,
        dc: 5,
    };
    let encoded = serde_json::to_string(&value).unwrap();
    assert_eq!(serde_json::from_str::<PowerValue>(&encoded).unwrap(), value);
    assert!(
        serde_json::from_str::<PowerValue>(r#"{"scheme":"x","ac":100,"dc":5,"current":true}"#)
            .is_err()
    );
}

#[cfg(not(windows))]
#[test]
fn linux_public_boundary_is_read_only_and_reports_unsupported() {
    assert!(read(SUB_USB, USBSELECTIVE)
        .unwrap_err()
        .to_string()
        .contains("only on Windows"));
    let value = PowerValue {
        scheme: SCHEME.into(),
        ac: 0,
        dc: 1,
    };
    assert!(write(SUB_USB, USBSELECTIVE, &value).is_err());
    assert!(write(
        SUB_USB,
        USBSELECTIVE,
        &PowerValue {
            scheme: "SCHEME_CURRENT".into(),
            ..value
        }
    )
    .unwrap_err()
    .to_string()
    .contains("Invalid snapshot"));
}

#[test]
fn boost_requires_a_known_vendor_and_its_advertised_capability_bit() {
    assert!(boost_flag(b"GenuineIntel", Some(1 << 1), None));
    assert!(boost_flag(b"AuthenticAMD", None, Some(1 << 9)));
    assert!(!boost_flag(b"GenuineIntel", Some(0), Some(1 << 9)));
    assert!(!boost_flag(b"AuthenticAMD", Some(1 << 1), Some(0)));
    assert!(!boost_flag(b"GenuineIntel", None, None));
    assert!(!boost_flag(b"Unknown CPU!", Some(u32::MAX), Some(u32::MAX)));
}
