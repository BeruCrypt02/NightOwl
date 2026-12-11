use crate::power::PowerValue;
use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Gaming,
    Gpu,
    Cpu,
    Background,
    Desktop,
    Privacy,
    Storage,
    Network,
}

impl Category {
    pub const ALL: [Self; 8] = [
        Self::Gaming,
        Self::Gpu,
        Self::Cpu,
        Self::Background,
        Self::Desktop,
        Self::Privacy,
        Self::Storage,
        Self::Network,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Gaming => "Gaming",
            Self::Gpu => "GPU & capture",
            Self::Cpu => "CPU & power",
            Self::Background => "Memory & background",
            Self::Desktop => "Desktop",
            Self::Privacy => "Privacy",
            Self::Storage => "Storage",
            Self::Network => "Network",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    Normal,
    Tradeoff,
    Advanced,
}

impl Risk {
    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "Preference",
            Self::Tradeoff => "Trade-off",
            Self::Advanced => "Advanced / test first",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Hive {
    User,
    Machine,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RegistryValue {
    pub kind: u32,
    pub bytes: Vec<u8>,
}

impl RegistryValue {
    pub fn dword(value: u32) -> Self {
        Self {
            kind: 4,
            bytes: value.to_le_bytes().to_vec(),
        }
    }

    pub fn string(value: &str) -> Self {
        Self {
            kind: 1,
            bytes: value
                .encode_utf16()
                .chain(std::iter::once(0))
                .flat_map(u16::to_le_bytes)
                .collect(),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Operation {
    Registry {
        hive: Hive,
        key: &'static str,
        name: &'static str,
        value: RegistryValue,
    },
    PowerPlan {
        guid: &'static str,
    },
    PowerValue {
        subgroup: &'static str,
        setting: &'static str,
        ac: u32,
    },
    Service {
        name: &'static str,
        startup: u32,
        stop: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Tweak {
    pub id: &'static str,
    pub name: &'static str,
    pub category: Category,
    pub description: &'static str,
    pub caution: &'static str,
    pub risk: Risk,
    pub admin: bool,
    pub restart: bool,
    pub source: &'static str,
    pub operation: Operation,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum Snapshot {
    Registry { value: Option<RegistryValue> },
    PowerPlan { guid: String },
    PowerValue { value: PowerValue },
    Service { startup: u32, running: bool },
}

impl Snapshot {
    pub fn desired(tweak: &Tweak, before: &Self) -> Result<Self> {
        match (&tweak.operation, before) {
            (Operation::Registry { value, .. }, Self::Registry { value: previous }) => {
                if previous.as_ref().is_some_and(|old| old.kind != value.kind) {
                    anyhow::bail!("Existing registry type differs from the supported type");
                }
                Ok(Self::Registry {
                    value: Some(value.clone()),
                })
            }
            (Operation::PowerPlan { guid }, Self::PowerPlan { .. }) => Ok(Self::PowerPlan {
                guid: (*guid).into(),
            }),
            (Operation::PowerValue { ac, .. }, Self::PowerValue { value }) => {
                Ok(Self::PowerValue {
                    value: PowerValue {
                        scheme: value.scheme.clone(),
                        ac: *ac,
                        dc: value.dc,
                    },
                })
            }
            (Operation::Service { startup, stop, .. }, Self::Service { running, .. }) => {
                Ok(Self::Service {
                    startup: *startup,
                    running: *running && !*stop,
                })
            }
            _ => anyhow::bail!("Setting snapshot does not match its operation"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanStatus {
    Change,
    AlreadySet,
    Unavailable(String),
}

#[derive(Clone, Debug)]
pub struct PlanRow {
    pub tweak: Tweak,
    pub before: Option<Snapshot>,
    pub after: Option<Snapshot>,
    pub status: PlanStatus,
}

pub trait Backend {
    fn check_applicability(&self, _tweak: &Tweak) -> Result<()> {
        Ok(())
    }
    fn read(&self, tweak: &Tweak) -> Result<Snapshot>;
    fn write(&self, tweak: &Tweak, value: &Snapshot) -> Result<()>;
    fn read_snapshot(&self, tweak: &Tweak, _context: Option<&Snapshot>) -> Result<Snapshot> {
        self.read(tweak)
    }
    fn write_snapshot(&self, tweak: &Tweak, value: &Snapshot) -> Result<()> {
        self.write(tweak, value)
    }
    fn identity(&self) -> Result<String>;
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>>;
    fn unprotect(&self, protected: &[u8]) -> Result<Vec<u8>>;
    fn is_admin(&self) -> bool;
}
