use crate::model::{Category, Hive, Operation, RegistryValue, Risk, Tweak};
use crate::power;

const EVA: &str =
    "https://github.com/EvaAsu/EvaAsu/blob/baab3937c7f12997865b7ad51c0260b5564bbb6b/EvaAsu.ps1";
const EDGE: &str = "https://learn.microsoft.com/en-us/deployedge/microsoft-edge-policies/";
const CHROME: &str = "https://chromeenterprise.google/policies/";
const POWER: &str = "https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/powercfg-command-line-options";
const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const EXPLORER: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const CONTENT: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";

#[allow(clippy::too_many_arguments)]
fn reg(
    id: &'static str,
    name: &'static str,
    category: Category,
    description: &'static str,
    caution: &'static str,
    risk: Risk,
    hive: Hive,
    key: &'static str,
    value_name: &'static str,
    value: RegistryValue,
    source: &'static str,
) -> Tweak {
    Tweak {
        id,
        name,
        category,
        description,
        caution,
        risk,
        admin: hive == Hive::Machine,
        restart: true,
        source,
        operation: Operation::Registry {
            hive,
            key,
            name: value_name,
            value,
        },
    }
}

pub fn all() -> Vec<Tweak> {
    use Category::*;
    use Hive::*;
    use Risk::*;
    let d = RegistryValue::dword;
    let s = RegistryValue::string;
    let mut tweaks = vec![
        reg("game-mode-auto", "Enable Game Mode", Gaming, "Ask Windows to prioritize a running game over some background work.", "A scheduling preference. Measure the games you play; gains vary.", Normal, User, r"Software\Microsoft\GameBar", "AutoGameModeEnabled", d(1), EVA),
        reg("game-mode-allow", "Allow automatic Game Mode", Gaming, "Allow Windows to enter Game Mode automatically.", "Use with Enable Game Mode. Does not overclock the CPU or GPU.", Normal, User, r"Software\Microsoft\GameBar", "AllowAutoGameMode", d(1), EVA),
        reg("capture-user", "Turn off game recording", Gpu, "Disable the current user's Windows game-recording preference.", "Windows recording and replay features may stop. Other recorders are separate.", Tradeoff, User, r"System\GameConfigStore", "GameDVR_Enabled", d(0), EVA),
        reg("capture-app", "Turn off app capture", Gpu, "Disable the current user's Windows app-capture preference.", "Use with game recording. Registry readback does not prove an active recording stopped.", Tradeoff, User, r"Software\Microsoft\Windows\CurrentVersion\GameDVR", "AppCaptureEnabled", d(0), EVA),
        reg("capture-policy", "Block Windows game capture", Gpu, "Apply the Windows game-recording policy for this PC.", "Disables Windows game capture for users. Policy support depends on Windows edition.", Tradeoff, Machine, r"SOFTWARE\Policies\Microsoft\Windows\GameDVR", "AllowGameDVR", d(0), "https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-applicationmanagement#allowgamedvr"),
        reg("gpu-transparency", "Reduce compositor effects", Gpu, "Turn off translucent Windows surfaces to reduce desktop composition work.", "Changes desktop appearance. This is not a graphics-memory expansion or FPS multiplier.", Normal, User, PERSONALIZE, "EnableTransparency", d(0), EVA),
        reg("taskbar-animations", "Reduce taskbar animation", Desktop, "Turn off taskbar animation for a more immediate desktop.", "Sign out or restart Explorer yourself after reviewing all changes.", Normal, User, EXPLORER, "TaskbarAnimations", d(0), EVA),
        reg("window-animations", "Reduce window animation", Desktop, "Disable the minimize/maximize animation preference.", "Applies after sign-out. Does not change game rendering.", Normal, User, r"Control Panel\Desktop\WindowMetrics", "MinAnimate", s("0"), EVA),
        reg("window-drag", "Outline windows while dragging", Desktop, "Draw a window outline instead of its full contents during dragging.", "A visual trade-off that can reduce desktop redraw work.", Tradeoff, User, r"Control Panel\Desktop", "DragFullWindows", s("0"), EVA),
        reg("menu-delay", "Shorten menu hover delay", Desktop, "Set the desktop menu-opening preference to 100 milliseconds.", "Affects supported shell menus after sign-out; not game input latency.", Normal, User, r"Control Panel\Desktop", "MenuShowDelay", s("100"), EVA),
        reg("dark-apps", "Dark application theme", Desktop, "Request the dark theme in applications that follow Windows colors.", "An appearance preference; does not save meaningful GPU power on every display.", Normal, User, PERSONALIZE, "AppsUseLightTheme", d(0), EVA),
        reg("dark-system", "Dark Windows theme", Desktop, "Request dark Windows system surfaces.", "An appearance preference, independent of application theme.", Normal, User, PERSONALIZE, "SystemUsesLightTheme", d(0), EVA),
        reg("file-extensions", "Show file extensions", Desktop, "Show complete filenames in File Explorer.", "Helps identify real file types; it is not a speed tweak.", Normal, User, EXPLORER, "HideFileExt", d(0), EVA),
        reg("explorer-this-pc", "Open Explorer at This PC", Desktop, "Use This PC as the Explorer launch location.", "Changes navigation rather than game performance.", Normal, User, EXPLORER, "LaunchTo", d(1), EVA),
        reg("task-view-off", "Hide the Task View button", Desktop, "Remove the Task View button from the taskbar.", "Virtual desktops remain available from their keyboard shortcut.", Normal, User, EXPLORER, "ShowTaskViewButton", d(0), EVA),
        reg("taskbar-search-off", "Hide taskbar search", Desktop, "Hide the taskbar search box while keeping Start search.", "Does not disable Windows Search indexing.", Normal, User, r"Software\Microsoft\Windows\CurrentVersion\Search", "SearchboxTaskbarMode", d(0), EVA),
        reg("explorer-compact", "Compact Explorer spacing", Desktop, "Use the compact File Explorer layout on Windows 11.", "Only offered on supported Windows 11 builds.", Normal, User, EXPLORER, "UseCompactMode", d(1), EVA),
        reg("taskbar-left", "Left-align the taskbar", Desktop, "Use left taskbar alignment on Windows 11.", "Only offered on Windows 11. NightOwl itself remains centered.", Normal, User, EXPLORER, "TaskbarAl", d(0), EVA),
        reg("widgets-off", "Hide Windows Widgets", Background, "Hide the Windows 11 Widgets entry point.", "Does not uninstall WebView or guarantee that every related process exits.", Tradeoff, User, EXPLORER, "TaskbarDa", d(0), EVA),
        reg("edge-startup-boost", "Stop Edge Startup Boost", Background, "Avoid keeping Edge startup processes running to accelerate browser launch.", "Edge may take longer to open. Requires Edge and browser restart.", Tradeoff, Machine, r"SOFTWARE\Policies\Microsoft\Edge", "StartupBoostEnabled", d(0), EDGE),
        reg("edge-background", "Stop Edge background mode", Background, "Prevent Edge background apps from continuing after its last window closes.", "Background browser notifications and extensions can stop.", Tradeoff, Machine, r"SOFTWARE\Policies\Microsoft\Edge", "BackgroundModeEnabled", d(0), EDGE),
        reg("edge-sleep-tabs", "Enable Edge sleeping tabs", Background, "Allow Edge to sleep inactive tabs and release some of their resources.", "Inactive sites may resume more slowly. Edge controls exceptions and supported versions.", Normal, Machine, r"SOFTWARE\Policies\Microsoft\Edge", "SleepingTabsEnabled", d(1), EDGE),
        reg("edge-sleep-timeout", "Sleep Edge tabs after 5 minutes", Background, "Set the sleeping-tab timeout to 300 seconds.", "Enable sleeping tabs too. Browser restart and a supported Edge version are required.", Tradeoff, Machine, r"SOFTWARE\Policies\Microsoft\Edge", "SleepingTabsTimeout", d(300), "https://learn.microsoft.com/en-us/deployedge/microsoft-edge-policies/sleepingtabstimeout"),
        reg("chrome-background", "Stop Chrome background mode", Background, "Prevent Chrome background apps from continuing after its last window closes.", "Background extensions and notifications can stop. Requires Chrome restart.", Tradeoff, Machine, r"SOFTWARE\Policies\Google\Chrome", "BackgroundModeEnabled", d(0), CHROME),
        reg("uwp-background", "Limit packaged-app background work", Background, "Turn off the Windows 10 global background-app permission.", "Packaged-app notifications or sync can stop. Does not stop ordinary Win32 programs.", Tradeoff, User, r"Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications", "GlobalUserDisabled", d(1), EVA),
        reg("advertising-id", "Turn off the advertising ID", Privacy, "Turn off the current user's advertising identifier.", "A privacy preference; no claim of a game-performance improvement.", Normal, User, r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo", "Enabled", d(0), EVA),
        reg("start-suggestions", "Reduce Start suggestions", Privacy, "Turn off the user's Windows Start suggestion preference.", "The visible effect depends on the Windows version and shell.", Normal, User, CONTENT, "SystemPaneSuggestionsEnabled", d(0), EVA),
        reg("silent-apps", "Limit suggested-app installation", Privacy, "Turn off the user's silent suggested-app installation preference.", "Does not remove applications that are already installed.", Normal, User, CONTENT, "SilentInstalledAppsEnabled", d(0), EVA),
        reg("windows-tips", "Turn off Windows tips", Privacy, "Turn off the subscribed Windows tips preference.", "Reduces promotional content where this preference is honored.", Normal, User, CONTENT, "SubscribedContent-338389Enabled", d(0), EVA),
        reg("search-highlights", "Turn off search highlights", Privacy, "Remove dynamic promotional highlights from Windows Search.", "Availability depends on the installed Windows shell.", Normal, User, r"Software\Microsoft\Windows\CurrentVersion\SearchSettings", "IsDynamicSearchBoxEnabled", d(0), EVA),
        reg("activity-publish", "Stop publishing activity history", Privacy, "Ask Windows not to publish user activity history.", "A managed policy preference. Does not erase existing history.", Tradeoff, Machine, r"SOFTWARE\Policies\Microsoft\Windows\System", "PublishUserActivities", d(0), EVA),
        reg("activity-upload", "Stop uploading activity history", Privacy, "Ask Windows not to upload user activity history.", "Does not erase existing history or disable all application telemetry.", Tradeoff, Machine, r"SOFTWARE\Policies\Microsoft\Windows\System", "UploadUserActivities", d(0), EVA),
        reg("activity-feed", "Turn off the activity feed", Privacy, "Turn off the Windows activity-feed policy preference.", "Windows Timeline and related activity features can stop.", Tradeoff, Machine, r"SOFTWARE\Policies\Microsoft\Windows\System", "EnableActivityFeed", d(0), EVA),
        reg("delivery-peer-off", "Stop update peer sharing", Network, "Use HTTP downloads instead of Delivery Optimization peer sharing.", "Windows updates remain enabled. This does not promise lower game ping.", Tradeoff, Machine, r"SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization", "DODownloadMode", d(0), "https://learn.microsoft.com/en-us/windows/deployment/do/waas-delivery-optimization-reference"),
        reg("edge-preloading", "Limit Edge page preloading", Network, "Turn off Edge network prediction and speculative page loading by policy.", "Can reduce speculative traffic; subsequent navigation can be slower.", Tradeoff, Machine, r"SOFTWARE\Policies\Microsoft\Edge", "NetworkPredictionOptions", d(2), EDGE),
        reg("chrome-preloading", "Limit Chrome page preloading", Network, "Turn off Chrome network prediction and speculative page loading by policy.", "Can reduce speculative traffic; subsequent navigation can be slower.", Tradeoff, Machine, r"SOFTWARE\Policies\Google\Chrome", "NetworkPredictionOptions", d(2), CHROME),
    ];
    for (id, name, guid, description) in [
        ("power-high", "Use High performance", "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c", "Activate the installed Windows High performance plan. May increase heat and idle power; measure the workload."),
        ("power-balanced", "Use Balanced", "381b4222-f694-41f0-9685-ff5bb260df2e", "Activate the installed Windows Balanced plan with demand-based power management."),
    ] {
        tweaks.push(Tweak { id, name, category: Cpu, description, caution: "Only existing schemes are offered. Selecting one plan clears the other plan selection.", risk: Tradeoff, admin: false, restart: false, source: POWER, operation: Operation::PowerPlan { guid } });
    }
    for (id, name, subgroup, setting, ac, description, caution, source) in [
        ("cpu-max-100", "Allow 100% maximum CPU state (AC)", power::SUB_PROCESSOR, power::PROCTHROTTLEMAX, 100, "Set maximum processor state to 100% on the current power plan while plugged in.", "Can increase heat and power if previously capped. Not an overclock or a guarantee against thermal throttling. Battery setting is unchanged.", "https://learn.microsoft.com/en-us/windows-hardware/customize/power-settings/options-for-perf-state-engine-maxperformance"),
        ("cpu-min-5", "Allow 5% minimum CPU state (AC)", power::SUB_PROCESSOR, power::PROCTHROTTLEMIN, 5, "Allow demand-based processor scaling down to a 5% minimum while plugged in.", "A power preference, not a fixed CPU clock. Choose this OR the 100% minimum. Battery setting is unchanged.", "https://learn.microsoft.com/en-us/windows-hardware/customize/power-settings/options-for-perf-state-engine-minperformance"),
        ("cpu-min-100", "Request 100% minimum CPU state (AC)", power::SUB_PROCESSOR, power::PROCTHROTTLEMIN, 100, "Request a 100% minimum processor state while plugged in for workload comparisons.", "May increase idle heat, fan noise and energy use without improving performance. Choose this OR the 5% minimum. Battery setting is unchanged.", "https://learn.microsoft.com/en-us/windows-hardware/customize/power-settings/options-for-perf-state-engine-minperformance"),
        ("cpu-boost-enabled", "Enable supported CPU boost policy (AC)", power::SUB_PROCESSOR, power::PERFBOOSTMODE, 1, "Set the processor performance boost policy to Enabled while plugged in, when CPU and setting support are detected.", "Firmware, thermal limits and the processor driver still control actual boost. Can increase power and heat. Battery setting is unchanged.", "https://learn.microsoft.com/en-us/windows-hardware/customize/power-settings/options-for-perf-state-engine-perfboostmode"),
        ("usb-suspend-off", "Disable USB selective suspend (AC)", power::SUB_USB, power::USBSELECTIVE, 0, "Disable selective USB suspension on the current plan while plugged in to investigate USB sleep or disconnect faults.", "Troubleshooting only: increases peripheral power consumption and may not fix the fault. Battery setting is unchanged.", "https://learn.microsoft.com/en-us/troubleshoot/microsoftteams/teams-rooms-and-devices/usb-selective-suspend-status-unhealthy"),
        ("pcie-aspm-off", "Disable PCIe link power saving (AC)", power::SUB_PCIEXPRESS, power::ASPM, 0, "Disable PCIe active-state link power saving while plugged in for a diagnosed link-power compatibility problem.", "Troubleshooting only: can increase device power and temperature. No universal latency or FPS improvement. Battery setting is unchanged.", "https://learn.microsoft.com/en-us/windows-hardware/customize/power-settings/pci-express-settings-link-state-power-management"),
    ] {
        tweaks.push(Tweak { id, name, category: Cpu, description, caution, risk: Advanced, admin: true, restart: false, source, operation: Operation::PowerValue { subgroup, setting, ac } });
    }
    for (id, name, service, category, description, caution) in [
        ("telemetry-service", "Disable diagnostic uploads service", "DiagTrack", Privacy, "Stop and disable Connected User Experiences and Telemetry.", "Diagnostic collection can be reduced; this does not disable every telemetry source."),
        ("search-service", "Disable content indexing service", "WSearch", Background, "Stop and disable the Windows Search indexing service.", "File/content search and some Outlook workflows become slower or incomplete. Choose only if you accept that trade-off."),
        ("printing-service", "Disable printing when unused", "Spooler", Background, "Stop and disable the Windows Print Spooler.", "Printing and print-to-PDF workflows can stop. Leave unchanged if you use them."),
        ("bluetooth-service", "Disable Bluetooth when unused", "bthserv", Background, "Stop and disable the Bluetooth support service.", "Bluetooth devices, pairing and related workflows can stop. Leave unchanged if you use them."),
    ] {
        tweaks.push(Tweak { id, name, category, description, caution, risk: Advanced, admin: true, restart: false, source: EVA, operation: Operation::Service { name: service, startup: 4, stop: true } });
    }
    tweaks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Snapshot;
    use std::collections::HashSet;

    #[test]
    fn every_selection_has_unique_identity_effect_and_a_real_source() {
        let tweaks = all();
        let mut ids = HashSet::new();
        let mut targets = HashSet::new();
        for tweak in &tweaks {
            assert!(ids.insert(tweak.id));
            assert!(tweak.source.starts_with("https://"));
            assert!(!tweak.description.is_empty() && !tweak.caution.is_empty());
            if let Operation::Registry {
                hive,
                key,
                name,
                value,
            } = &tweak.operation
            {
                assert!(targets.insert(format!("{hive:?}/{key}/{name}")));
                assert!(value.kind == 1 || value.kind == 4);
                assert_eq!(tweak.admin, *hive == Hive::Machine);
            }
        }
        assert!(tweaks.iter().any(|t| t.category == Category::Gpu));
        assert!(tweaks
            .iter()
            .any(|t| matches!(t.operation, Operation::Service { .. })));
    }

    #[test]
    fn snapshots_preserve_type_and_reject_a_mismatched_operation() {
        let tweak = all().remove(0);
        let before = Snapshot::Registry { value: None };
        assert_eq!(
            Snapshot::desired(&tweak, &before).unwrap(),
            Snapshot::Registry {
                value: Some(RegistryValue::dword(1))
            }
        );
        assert!(Snapshot::desired(
            &tweak,
            &Snapshot::Registry {
                value: Some(RegistryValue::string("1"))
            }
        )
        .is_err());
        assert!(Snapshot::desired(
            &tweak,
            &Snapshot::PowerPlan {
                guid: String::new()
            }
        )
        .is_err());
    }

    #[test]
    fn power_preferences_change_ac_only_and_preserve_exact_originals() {
        let tweaks: Vec<_> = all()
            .into_iter()
            .filter(|t| matches!(t.operation, Operation::PowerValue { .. }))
            .collect();
        assert_eq!(tweaks.len(), 6);
        let original = power::PowerValue {
            scheme: "381b4222-f694-41f0-9685-ff5bb260df2e".into(),
            ac: 37,
            dc: 19,
        };
        for tweak in tweaks {
            let Operation::PowerValue {
                subgroup,
                setting,
                ac,
            } = tweak.operation
            else {
                unreachable!()
            };
            assert!(crate::engine::valid_guid(subgroup) && crate::engine::valid_guid(setting));
            let before = Snapshot::PowerValue {
                value: original.clone(),
            };
            let Snapshot::PowerValue { value } = Snapshot::desired(&tweak, &before).unwrap() else {
                unreachable!()
            };
            assert_eq!(value.scheme, original.scheme);
            assert_eq!(value.dc, original.dc);
            assert_eq!(value.ac, ac);
            assert_eq!(
                before,
                Snapshot::PowerValue {
                    value: original.clone()
                }
            );
            assert!(Snapshot::desired(
                &tweak,
                &Snapshot::PowerPlan {
                    guid: original.scheme.clone()
                }
            )
            .is_err());
        }
    }
}
