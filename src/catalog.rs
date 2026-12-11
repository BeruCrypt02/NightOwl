use crate::model::{Category, Hive, Operation, RegistryValue, Risk, Tweak};
use crate::power;

mod expanded;

const EVA: &str = "https://learn.microsoft.com/en-us/windows/configuration/";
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
    let source = if source == EVA {
        match id {
            "game-mode-auto" | "game-mode-allow" => "https://support.xbox.com/en-US/help/games-apps/game-setup-and-play/use-game-mode-gaming-on-pc",
            "window-animations" | "window-drag" | "menu-delay" | "taskbar-animations" => "https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-systemparametersinfow",
            "capture-user" | "capture-app" => "https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-applicationmanagement#allowgamedvr",
            "dark-apps" | "dark-system" => "https://learn.microsoft.com/en-us/windows/apps/desktop/modernize/ui/apply-windows-themes",
            "file-extensions" | "explorer-this-pc" | "explorer-compact" => "https://learn.microsoft.com/en-us/windows/win32/api/shlobj_core/ns-shlobj_core-shellstatea",
            "taskbar-left" | "taskbar-search-off" | "task-view-off" => "https://learn.microsoft.com/en-us/windows/configuration/taskbar/",
            "widgets-off" => "https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-newsandinterests#allownewsandinterests",
            "uwp-background" => "https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-privacy#letappsruninbackground",
            "advertising-id" => "https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-privacy#disableadvertisingid",
            "start-suggestions" | "silent-apps" => "https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-experience#allowwindowsconsumerfeatures",
            "windows-tips" => "https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-experience#allowwindowstips",
            "search-highlights" => "https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-search#allowsearchhighlights",
            "activity-publish" => "https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-privacy#publishuseractivities",
            "activity-upload" => "https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-privacy#uploaduseractivities",
            "activity-feed" => "https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-privacy#enableactivityfeed",
            _ => "https://learn.microsoft.com/en-us/windows/privacy/manage-connections-from-windows-operating-system-components-to-microsoft-services",
        }
    } else {
        source
    };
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
        reg("edge-energy-saver", "Enable Edge energy saver on low battery", Background, "Enable Edge energy saver while unplugged with a low battery using the current performance policy.", "Requires Edge 160 or newer and a battery. Can reduce browser responsiveness; no effect on a plugged-in desktop. Check edge://policy after restart.", Tradeoff, Machine, r"SOFTWARE\Policies\Microsoft\Edge", "BatterySaverModeAvailability", d(1), "https://learn.microsoft.com/en-us/deployedge/microsoft-edge-policies/batterysavermodeavailability"),
        reg("edge-auto-discard", "Allow Edge to discard inactive tabs", Background, "Keep Edge's automatic discarding of long-inactive background tabs enabled to reclaim memory.", "Requires Edge 120 or newer. Already enabled by default. Discarded tabs reload when revisited. Does not apply to profiles signed in with a personal Microsoft account; check edge://policy.", Tradeoff, Machine, r"SOFTWARE\Policies\Microsoft\Edge", "AutoDiscardSleepingTabsEnabled", d(1), "https://learn.microsoft.com/en-us/deployedge/microsoft-edge-policies/autodiscardsleepingtabsenabled"),
        reg("edge-feedback-off", "Turn off Edge feedback submission", Privacy, "Disable Edge's feedback, suggestion and survey submission feature.", "Requires Edge 77 or newer and browser restart. Prevents manually reporting browser issues through Edge Feedback; does not disable diagnostic collection.", Tradeoff, Machine, r"SOFTWARE\Policies\Microsoft\Edge", "UserFeedbackAllowed", d(0), "https://learn.microsoft.com/en-us/deployedge/microsoft-edge-policies/userfeedbackallowed"),
        reg("chrome-memory-saver", "Enable Chrome Memory Saver", Background, "Allow Chrome to reclaim memory by discarding eligible inactive background tabs.", "Requires Chrome 108 or newer. Returning to discarded tabs reloads them. Chrome chooses eligible tabs; verify chrome://policy after restarting the browser.", Tradeoff, Machine, r"SOFTWARE\Policies\Google\Chrome", "HighEfficiencyModeEnabled", d(1), "https://chromeenterprise.google/policies/#HighEfficiencyModeEnabled"),
        reg("chrome-memory-balanced", "Use balanced Chrome memory savings", Background, "Set Chrome Memory Saver to the balanced savings level rather than maximum or moderate savings.", "Requires Chrome 126 or newer and Memory Saver enabled separately. Tabs can reload and generate more traffic; this policy alone does not enable Memory Saver.", Tradeoff, Machine, r"SOFTWARE\Policies\Google\Chrome", "MemorySaverModeSavings", d(1), "https://chromeenterprise.google/policies/#MemorySaverModeSavings"),
        reg("clipboard-cloud-off", "Turn off cross-device clipboard sync", Privacy, "Prevent clipboard content from being synchronized across devices signed into the same account.", "Windows Pro, Enterprise, Education or IoT Enterprise only; unavailable on Home. Stops cross-device paste. Local copy and paste remains available; existing cloud data is not erased.", Tradeoff, Machine, r"Software\Policies\Microsoft\Windows\System", "AllowCrossDeviceClipboard", d(0), "https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-privacy#allowcrossdeviceclipboard"),
        reg("clipboard-history-off", "Turn off clipboard history", Privacy, "Prevent Windows from retaining a multi-item clipboard history in memory.", "Windows Pro, Enterprise, Education or IoT Enterprise only; unavailable on Home. Win+V history becomes unavailable. Ordinary copy and paste remains available; restoring the preference does not recover lost history.", Tradeoff, Machine, r"Software\Policies\Microsoft\Windows\System", "AllowClipboardHistory", d(0), "https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-experience#allowclipboardhistory"),
        reg("tailored-experiences-off", "Stop diagnostic-data personalization", Privacy, "Prevent Windows from using diagnostic data to personalize tips, offers and recommendations for this user.", "Windows Pro, Enterprise, Education or IoT Enterprise only; unavailable on Home. Suggestions can still appear with less personalization. Does not turn off diagnostic data collection.", Normal, User, r"Software\Policies\Microsoft\Windows\CloudContent", "DisableTailoredExperiencesWithDiagnosticData", d(1), "https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-experience#allowtailoredexperienceswithdiagnosticdata"),
        reg("feedback-notifications-off", "Stop Windows feedback questions", Privacy, "Prevent Windows Feedback from showing prompts asking for feedback.", "Windows Pro, Enterprise, Education or IoT Enterprise only; unavailable on Home. Manual feedback remains available. Does not disable diagnostics or application notifications.", Normal, Machine, r"Software\Policies\Microsoft\Windows\DataCollection", "DoNotShowFeedbackNotifications", d(1), "https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-experience#donotshowfeedbacknotifications"),
        reg("spotlight-third-party-off", "Hide third-party Spotlight suggestions", Privacy, "Prevent third-party app and content suggestions in Windows Spotlight features for this user.", "Windows Pro, Enterprise, Education or IoT Enterprise only; unavailable on Home. Microsoft suggestions can remain. Does not uninstall suggested apps already on the PC.", Normal, User, r"Software\Policies\Microsoft\Windows\CloudContent", "DisableThirdPartySuggestions", d(1), "https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-experience#allowthirdpartysuggestionsinwindowsspotlight"),
        reg("settings-suggestions-off", "Hide promotional Settings suggestions", Desktop, "Turn off Windows Spotlight suggestions in the Settings app for this user.", "Windows Enterprise, Education or IoT Enterprise only; unavailable on Pro and Home. Removes feature-discovery suggestions in Settings; other Windows recommendations are separate.", Normal, User, r"Software\Policies\Microsoft\Windows\CloudContent", "DisableWindowsSpotlightOnSettings", d(1), "https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-experience#allowwindowsspotlightonsettings"),
        reg("welcome-experience-off", "Skip the Windows welcome experience", Desktop, "Prevent the Spotlight welcome experience that introduces changes after Windows and app updates.", "Windows Enterprise, Education or IoT Enterprise only; unavailable on Pro and Home. Can hide introductions to new features. Windows updates and first-time privacy choices remain enabled.", Normal, User, r"Software\Policies\Microsoft\Windows\CloudContent", "DisableWindowsSpotlightWindowsWelcomeExperience", d(1), "https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-experience#allowwindowsspotlightwindowswelcomeexperience"),
        reg("power-throttling-off", "Turn off background power throttling", Cpu, "Disable Windows power throttling for background work through the machine power policy.", "Windows 10 21H2 or newer, Pro, Enterprise, Education or IoT Enterprise only. Can increase heat, fan noise and battery drain; not a guaranteed FPS improvement. This affects battery operation too.", Advanced, Machine, r"SYSTEM\CurrentControlSet\Control\Power\PowerThrottling", "PowerThrottlingOff", d(1), "https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-admx-power#powerthrottlingturnoff"),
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
        ("sleep-timeout-off", "Prevent automatic idle sleep (AC)", "238c9fa8-0aad-41ed-83f4-97be242c8f20", "29f6c1db-86da-48c5-9fdb-f2b67b1f44da", 0, "Set the current plan's idle sleep timeout to Never while plugged in.", "The PC can remain awake unattended, consuming power. Does not disable manual sleep, lid actions or other sleep requests. Battery timeout is unchanged.", "https://learn.microsoft.com/en-us/windows-hardware/customize/power-settings/sleep-settings-sleep-idle-timeout"),
        ("hybrid-sleep-off", "Disable hybrid sleep (AC)", "238c9fa8-0aad-41ed-83f4-97be242c8f20", "94ac6d29-73ce-41a6-809f-6363ba21b47e", 0, "Disable the current plan's hybrid sleep option while plugged in, when the setting is available.", "Sleeping work may be lost after power failure without the hybrid hibernation copy. Does not disable normal sleep or hibernation globally. Battery setting is unchanged.", "https://learn.microsoft.com/en-us/windows-hardware/customize/power-settings/sleep-settings-hybrid-sleep"),
        ("disk-idle-off", "Prevent idle disk power-down (AC)", "0012ee47-9041-4b5d-9b77-535fba8b1442", "6738e2c4-e8a5-4a42-b16a-e040e769756e", 0, "Set the current plan's disk idle power-down timeout to Never while plugged in.", "Can increase drive power, temperature and noise. Firmware or storage drivers may still manage device power; this does not control every HDD head-parking feature. Battery setting is unchanged.", "https://learn.microsoft.com/en-us/windows-hardware/customize/power-settings/disk-settings-disk-idle-timeout"),
    ] {
        tweaks.push(Tweak { id, name, category: Cpu, description, caution, risk: Advanced, admin: true, restart: false, source, operation: Operation::PowerValue { subgroup, setting, ac } });
    }
    for (id, name, service, category, description, caution) in [
        ("telemetry-service", "Disable diagnostic uploads service", "DiagTrack", Privacy, "Stop and disable Connected User Experiences and Telemetry.", "Diagnostic collection can be reduced; this does not disable every telemetry source."),
        ("search-service", "Disable content indexing service", "WSearch", Background, "Stop and disable the Windows Search indexing service.", "File/content search and some Outlook workflows become slower or incomplete. Choose only if you accept that trade-off."),
        ("printing-service", "Disable printing when unused", "Spooler", Background, "Stop and disable the Windows Print Spooler.", "Printing and print-to-PDF workflows can stop. Leave unchanged if you use them."),
        ("bluetooth-service", "Disable Bluetooth when unused", "bthserv", Background, "Stop and disable the Bluetooth support service.", "Bluetooth devices, pairing and related workflows can stop. Leave unchanged if you use them."),
        ("compatibility-assistant-off", "Disable automatic compatibility assistance", "PcaSvc", Background, "Stop and disable the Program Compatibility Assistant service when testing a known compatibility conflict.", "Automatic compatibility detection and fixes can stop. Leave unchanged for legacy applications or FiveM; this is not a general gaming preset."),
        ("data-usage-service-off", "Disable network data-usage accounting", "DusmSvc", Network, "Stop and disable the service that maintains Windows data-usage accounting.", "Per-app data-usage reports can stop updating. Metered-connection and data-limit workflows may be affected; leave unchanged if you use them."),
    ] {
        tweaks.push(Tweak { id, name, category, description, caution, risk: Advanced, admin: true, restart: false, source: "https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nf-winsvc-changeserviceconfigw", operation: Operation::Service { name: service, startup: 4, stop: true } });
    }
    expanded::extend(&mut tweaks);
    tweaks
}

#[cfg(windows)]
pub(crate) fn minimum_windows_build(id: &str) -> u32 {
    match id {
        "widgets-off" | "widgets-policy-off" | "taskbar-left" | "taskbar-chat-off"
        | "explorer-compact" => 22000,
        "legacy-copilot-off" => 22631,
        "power-throttling-off" | "explorer-search-suggestions-off" => 19044,
        _ => 17763,
    }
}

#[cfg(windows)]
pub(crate) fn minimum_browser_major(id: &str) -> Option<u32> {
    match id {
        "edge-energy-saver" => Some(160),
        "edge-auto-discard" => Some(120),
        "edge-feedback-off" => Some(77),
        "chrome-memory-saver" => Some(108),
        "chrome-memory-balanced" => Some(126),
        _ => None,
    }
}

#[cfg(windows)]
pub(crate) fn check_policy_support(
    id: &str,
    edition: &str,
    browser_major: Option<u32>,
) -> anyhow::Result<()> {
    if let Some(minimum) = minimum_browser_major(id) {
        anyhow::ensure!(
            browser_major.is_some_and(|major| major >= minimum),
            "This policy requires browser version {minimum} or newer; the installed executable version must be readable"
        );
    }
    let enterprise_only = matches!(
        id,
        "settings-suggestions-off"
            | "welcome-experience-off"
            | "consumer-experiences-off"
            | "diagnostic-data-off"
    );
    if enterprise_only
        || matches!(
            id,
            "clipboard-cloud-off"
                | "clipboard-history-off"
                | "tailored-experiences-off"
                | "feedback-notifications-off"
                | "spotlight-third-party-off"
                | "widgets-policy-off"
                | "error-reporting-off"
                | "driver-updates-off"
                | "explorer-search-suggestions-off"
                | "legacy-copilot-off"
                | "power-throttling-off"
                | "activity-feed"
                | "activity-publish"
                | "activity-upload"
        )
    {
        let edition_name = edition.to_ascii_lowercase();
        let enterprise = matches!(
            edition_name.as_str(),
            "enterprise"
                | "enterprisen"
                | "enterprises"
                | "enterprisesn"
                | "education"
                | "educationn"
                | "iotenterprise"
                | "iotenterprises"
        );
        let professional = matches!(
            edition_name.as_str(),
            "professional"
                | "professionaln"
                | "professionalworkstation"
                | "professionalworkstationn"
                | "professionaleducation"
                | "professionaleducationn"
        );
        anyhow::ensure!(
            enterprise || (!enterprise_only && professional),
            "This Windows policy is unsupported on this edition ({edition}); requires {}",
            if enterprise_only {
                "Enterprise, Education or IoT Enterprise"
            } else {
                "Pro, Enterprise, Education or IoT Enterprise"
            }
        );
    }
    Ok(())
}
