use crate::model::{Hive, Operation, Risk, Tweak};
use crate::system::SystemInfo;

#[derive(Clone, Debug)]
pub struct Recommendation {
    pub id: &'static str,
    pub reason: &'static str,
}

#[derive(Clone, Debug)]
pub struct RecommendationPlan {
    pub facts: Vec<String>,
    pub notes: Vec<&'static str>,
    pub items: Vec<Recommendation>,
}

pub fn build(info: &SystemInfo, catalog: &[Tweak], admin: bool) -> RecommendationPlan {
    let memory = info
        .memory_gib
        .filter(|value| value.is_finite() && *value > 0.0);
    let low_memory = memory.is_some_and(|value| value <= 8.0);
    let mut facts = Vec::new();
    for (label, value) in [("OS", info.os.as_str()), ("CPU", info.cpu.as_str())] {
        let value = value.trim();
        facts.push(format!(
            "{label}: {}",
            if value.is_empty() {
                "unavailable"
            } else {
                value
            }
        ));
    }
    let graphics: Vec<_> = info
        .gpu
        .iter()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .collect();
    if graphics.is_empty() {
        facts.push("GPU: unavailable".into());
    } else {
        facts.extend(
            graphics
                .into_iter()
                .map(|value| format!("GPU (reported): {value}")),
        );
    }
    facts.push(match memory {
        Some(value) => format!("Reported RAM: {value} GiB"),
        None => "RAM: unavailable or invalid".into(),
    });
    facts.extend(
        info.notes
            .iter()
            .filter(|note| !note.trim().is_empty())
            .map(|note| format!("Inventory note: {note}")),
    );

    let notes = vec![
        "These are optional user preferences. Read each description and caution, uncheck anything you do not want, then Review before Apply.",
        "CPU/GPU model names are inventory facts, not performance tiers. This plan does not benchmark hardware or predict FPS.",
        "Reported RAM is not free memory or measured memory pressure. Review must still check current settings and Windows support.",
        match memory {
            None => "RAM is unavailable or invalid; memory-dependent preferences are omitted.",
            Some(_) if low_memory => "Reported RAM is 8 GiB or less. Optional visual simplifications cannot add physical memory or guarantee a measurable memory saving; review startup apps and workload memory use separately.",
            Some(_) => "Reported RAM is above 8 GiB; its capacity alone does not justify extra visual changes. Workload memory needs can still exceed available RAM.",
        },
    ];

    let rules = [
        ("file-extensions", "Hardware-independent preference: show complete filenames in Explorer so file types are easier to identify. This does not change performance.", true),
        ("windows-tips", "Hardware-independent preference: hide promotional Windows tips where this preference is honored, reducing distractions without disabling application notifications.", true),
        ("gpu-transparency", "Reported RAM is 8 GiB or less: optionally use opaque Windows surfaces to simplify desktop composition. This changes appearance, not graphics-memory capacity.", low_memory),
        ("taskbar-animations", "Reported RAM is 8 GiB or less: optionally remove taskbar animation for more immediate desktop transitions. Keep it unchecked if you prefer the animation.", low_memory),
        ("window-animations", "Reported RAM is 8 GiB or less: optionally remove minimize/maximize animation to simplify window transitions. This does not change game rendering.", low_memory),
    ];
    let mut items = Vec::new();
    let mut targets: Vec<(&str, &str)> = Vec::new();
    for (id, reason, enabled) in rules {
        if !enabled {
            continue;
        }
        let mut matches = catalog.iter().filter(|tweak| tweak.id == id);
        let Some(tweak) = matches.next() else {
            continue;
        };
        if matches.next().is_some() || tweak.risk != Risk::Normal || (tweak.admin && !admin) {
            continue;
        }
        let Operation::Registry {
            hive: Hive::User,
            key,
            name,
            ..
        } = &tweak.operation
        else {
            continue;
        };
        if targets.iter().any(|(previous_key, previous_name)| {
            previous_key.eq_ignore_ascii_case(key) && previous_name.eq_ignore_ascii_case(name)
        }) {
            continue;
        }
        targets.push((key, name));
        items.push(Recommendation { id, reason });
    }
    RecommendationPlan {
        facts,
        notes,
        items,
    }
}
