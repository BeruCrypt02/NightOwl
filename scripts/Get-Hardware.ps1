Set-StrictMode -Off
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
$script:clock = [Diagnostics.Stopwatch]::StartNew()
$script:errors = New-Object 'System.Collections.Generic.List[string]'
$script:summary = @{}
$script:computer = @()

function Read-Cim {
    param([string]$Class, [string[]]$Properties, [string]$Namespace = 'root/cimv2', [string]$Filter)
    if ($script:clock.Elapsed.TotalSeconds -ge 24) {
        $script:errors.Add("${Class}: not queried; collection time budget exhausted")
        return
    }
    try {
        $arguments = @{ ClassName = $Class; Property = $Properties; Namespace = $Namespace; OperationTimeoutSec = 2; ErrorAction = 'Stop' }
        if ($Filter) { $arguments.Filter = $Filter }
        $items = @(Get-CimInstance @arguments | Select-Object -First 257)
        if ($items.Count -eq 0) { $script:errors.Add("${Class}: no devices or readable records reported") }
        if ($items.Count -gt 256) { $script:errors.Add("${Class}: limited to 256 records") }
        $items | Select-Object -First 256
    } catch {
        $script:errors.Add("${Class}: unavailable ($($_.Exception.GetType().Name))")
    }
}

function Read-Registry {
    param([string]$Path, [string]$Source = 'Registry')
    try { Get-ItemProperty -LiteralPath $Path -ErrorAction Stop }
    catch { $script:errors.Add($Source + ': unavailable (' + $_.Exception.GetType().Name + ')') }
}

function Text($Value) {
    if ($null -eq $Value) { return 'unavailable' }
    $valueText = (([string]$Value) -replace '[\x00-\x1f\x7f-\x9f\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]', ' ').Trim()
    if (-not $valueText) { return 'unavailable' }
    if ($valueText.Length -gt 1024) {
        $length = 1007
        if ([char]::IsHighSurrogate($valueText[$length - 1])) { $length-- }
        return $valueText.Substring(0, $length) + ' [text truncated]'
    }
    $valueText
}

function Positive($Value) {
    $number = 0.0
    if ([double]::TryParse([string]$Value, [Globalization.NumberStyles]::Float, [Globalization.CultureInfo]::InvariantCulture, [ref]$number) -and
        $number -gt 0 -and -not [double]::IsInfinity($number) -and -not [double]::IsNaN($number)) { return $number }
}

function GiB($Value, [switch]$AllowZero) {
    if ($AllowZero -and $null -ne $Value -and [string]$Value -eq '0') { return '0 GiB' }
    $number = Positive $Value
    if ($null -eq $number) { return 'capacity unavailable' }
    if ($number -ge 1GB) { return ($number / 1GB).ToString('0.##', [Globalization.CultureInfo]::InvariantCulture) + ' GiB' }
    if ($number -ge 1MB) { return ($number / 1MB).ToString('0.##', [Globalization.CultureInfo]::InvariantCulture) + ' MiB' }
    if ($number -ge 1KB) { return ($number / 1KB).ToString('0.##', [Globalization.CultureInfo]::InvariantCulture) + ' KiB' }
    $number.ToString('0.##', [Globalization.CultureInfo]::InvariantCulture) + ' bytes'
}

function Fields($Item, $Names) {
    $parts = foreach ($label in $Names.Keys) { $label + '=' + (Text $Item.($Names[$label])) }
    $parts -join ' / '
}

function Code($Value, $Names) {
    $key = [string]$Value
    if ($Names.ContainsKey($key)) { return $Names[$key] + ' (' + $key + ')' }
    'Unmapped/unknown (' + (Text $Value) + ')'
}

function Source([string]$Name, [scriptblock]$Read) {
    $script:errors.Clear()
    $script:summary = @{}
    $entries = New-Object 'System.Collections.Generic.List[string]'
    try {
        & $Read | ForEach-Object { if ($null -ne $_) { $entries.Add((Text $_)) } }
    } catch {
        $script:errors.Add('Source failed (' + $_.Exception.GetType().Name + '); completed entries retained')
    }
    $allEntries = @($script:errors.ToArray()) + @($entries.ToArray())
    $allEntries = @($allEntries | ForEach-Object { Text $_ })
    if ($allEntries.Count -eq 0) { $allEntries = @('No devices or readable data reported by this source') }
    if ($allEntries.Count -gt 256) {
        $omitted = $allEntries.Count - 255
        $allEntries = @($allEntries | Select-Object -First 255) + @("[Inventory truncated: $omitted entries omitted; limit 256 per list]")
    }
    $record = @{ name = $Name; entries = @($allEntries) }
    foreach ($key in $script:summary.Keys) {
        $value = $script:summary[$key]
        if ($value -is [string]) { $record[$key] = Text $value }
        elseif ($value -is [array]) { $record[$key] = @($value | ForEach-Object { Text $_ }) }
        else { $record[$key] = $value }
    }
    $record | ConvertTo-Json -Depth 5 -Compress
    [Console]::Out.Flush()
}

Source 'Operating system' {
    $version = Read-Registry 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion' 'Windows version registry'
    if ($version) {
        Fields $version ([ordered]@{ 'Registry product (may be stale)' = 'ProductName'; Edition = 'EditionID'; Release = 'DisplayVersion'; Build = 'CurrentBuildNumber'; Revision = 'UBR'; Installation = 'InstallationType' })
        $script:summary.os = 'Windows / registry build ' + (Text $version.CurrentBuildNumber) + ' / edition ' + (Text $version.EditionID)
    }
    $systems = @(Read-Cim 'Win32_OperatingSystem' @('Caption', 'Version', 'BuildNumber', 'OSArchitecture', 'OperatingSystemSKU', 'ProductType'))
    foreach ($item in $systems) {
        $build = Text $item.BuildNumber
        if ($version -and [string]$version.CurrentBuildNumber -eq [string]$item.BuildNumber -and $null -ne $version.UBR) { $build += '.' + (Text $version.UBR) }
        $name = (Text $item.Caption) + ' / version ' + (Text $item.Version) + ' / build ' + $build + ' / ' + (Text $item.OSArchitecture)
        $name
        Fields $item ([ordered]@{ SKU = 'OperatingSystemSKU'; 'Product type' = 'ProductType' })
        if ($item.Caption) { $script:summary.os = $name }
    }
}

Source 'CPU' {
    $cpus = @(Read-Cim 'Win32_Processor' @('Name', 'Manufacturer', 'SocketDesignation', 'NumberOfCores', 'NumberOfEnabledCore', 'NumberOfLogicalProcessors', 'MaxClockSpeed', 'CurrentClockSpeed', 'L2CacheSize', 'L3CacheSize', 'Architecture', 'AddressWidth', 'DataWidth', 'VirtualizationFirmwareEnabled', 'SecondLevelAddressTranslationExtensions'))
    $names = @($cpus | ForEach-Object { if ($_.Name) { Text $_.Name } } | Select-Object -Unique)
    if ($names.Count -gt 0) {
        $name = $names -join ' + '
        if (@($cpus | Where-Object { -not (Positive $_.NumberOfCores) }).Count -eq 0) { $name += ' / ' + ($cpus | Measure-Object NumberOfCores -Sum).Sum + ' cores' }
        if (@($cpus | Where-Object { -not (Positive $_.NumberOfLogicalProcessors) }).Count -eq 0) { $name += ' / ' + ($cpus | Measure-Object NumberOfLogicalProcessors -Sum).Sum + ' logical threads' }
        $script:summary.cpu = $name
    }
    foreach ($item in $cpus) {
        Fields $item ([ordered]@{ Model = 'Name'; Manufacturer = 'Manufacturer'; Socket = 'SocketDesignation'; Cores = 'NumberOfCores'; 'Enabled cores' = 'NumberOfEnabledCore'; Threads = 'NumberOfLogicalProcessors'; 'Maximum MHz (WMI)' = 'MaxClockSpeed'; 'Current MHz (WMI)' = 'CurrentClockSpeed'; 'L2 KiB' = 'L2CacheSize'; 'L3 KiB' = 'L3CacheSize'; 'Architecture code' = 'Architecture'; 'Address bits' = 'AddressWidth'; 'Data bits' = 'DataWidth'; 'Firmware virtualization' = 'VirtualizationFirmwareEnabled'; SLAT = 'SecondLevelAddressTranslationExtensions' })
        'CPU architecture: ' + (Code $item.Architecture @{ '0' = 'x86'; '5' = 'ARM'; '6' = 'Itanium'; '9' = 'x64'; '12' = 'ARM64' })
    }
    'WMI clocks/cache are firmware/provider reports, not continuous clock or temperature measurements; zero cache sizes may mean unknown'
}

Source 'Graphics' {
    $gpus = @(Read-Cim 'Win32_VideoController' @('Name', 'AdapterCompatibility', 'VideoProcessor', 'DriverVersion', 'DriverDate', 'InstalledDisplayDrivers', 'AdapterRAM', 'PNPDeviceID', 'CurrentHorizontalResolution', 'CurrentVerticalResolution', 'CurrentRefreshRate', 'Status'))
    $names = New-Object 'System.Collections.Generic.List[string]'
    foreach ($item in $gpus) {
        $name = (Text $item.Name) + ' / driver ' + (Text $item.DriverVersion)
        $names.Add($name)
        $name
        Fields $item ([ordered]@{ Vendor = 'AdapterCompatibility'; Processor = 'VideoProcessor'; 'Driver date' = 'DriverDate'; 'Driver files' = 'InstalledDisplayDrivers'; Width = 'CurrentHorizontalResolution'; Height = 'CurrentVerticalResolution'; 'Reported Hz' = 'CurrentRefreshRate'; Status = 'Status' })
        $memory = $null
        if ($item.PNPDeviceID) {
            $device = Read-Registry ('HKLM:\SYSTEM\CurrentControlSet\Enum\' + $item.PNPDeviceID) 'Matched GPU device registry'
            if ($device -and $device.Driver) {
                $driver = Read-Registry ('HKLM:\SYSTEM\CurrentControlSet\Control\Class\' + $device.Driver) 'Matched GPU driver registry'
                if ($driver) { $memory = Positive $driver.'HardwareInformation.qwMemorySize' }
            }
        }
        if ($null -ne $memory) { 'Driver registry adapter memory (64-bit): ' + (GiB $memory) }
        elseif (Positive $item.AdapterRAM) { 'WMI AdapterRAM: ' + (GiB $item.AdapterRAM) + ' (32-bit field; can truncate; dedicated VRAM unverified)' }
        else { 'Adapter memory / dedicated VRAM unavailable from readable driver sources' }
    }
    $script:summary.gpu = @($names.ToArray())
    'Adapter memory is provider-reported; shared system RAM is not added to dedicated VRAM. Display modes may be unavailable for inactive adapters'
}

Source 'Memory' {
    $script:computer = @(Read-Cim 'Win32_ComputerSystem' @('Manufacturer', 'Model', 'SystemType', 'TotalPhysicalMemory'))
    if ($script:computer.Count -gt 0 -and (Positive $script:computer[0].TotalPhysicalMemory)) {
        $script:summary.memory_gib = [double]$script:computer[0].TotalPhysicalMemory / 1GB
        'OS-visible physical memory: ' + (GiB $script:computer[0].TotalPhysicalMemory)
    }
    $dimms = @(Read-Cim 'Win32_PhysicalMemory' @('DeviceLocator', 'BankLabel', 'Manufacturer', 'PartNumber', 'Capacity', 'Speed', 'ConfiguredClockSpeed', 'SMBIOSMemoryType', 'FormFactor', 'DataWidth', 'TotalWidth', 'ConfiguredVoltage'))
    foreach ($item in $dimms) {
        (Fields $item ([ordered]@{ Slot = 'DeviceLocator'; Bank = 'BankLabel'; Manufacturer = 'Manufacturer'; Part = 'PartNumber' })) + ' / ' + (GiB $item.Capacity)
        Fields $item ([ordered]@{ 'Rated speed (SMBIOS)' = 'Speed'; 'Configured speed (SMBIOS)' = 'ConfiguredClockSpeed'; 'Memory type code' = 'SMBIOSMemoryType'; 'Form factor code' = 'FormFactor'; 'Data bits' = 'DataWidth'; 'Total bits' = 'TotalWidth'; 'Configured mV' = 'ConfiguredVoltage' })
        'Memory type: ' + (Code $item.SMBIOSMemoryType @{ '20' = 'DDR'; '21' = 'DDR2'; '24' = 'DDR3'; '26' = 'DDR4'; '27' = 'LPDDR'; '28' = 'LPDDR2'; '29' = 'LPDDR3'; '30' = 'LPDDR4'; '34' = 'DDR5'; '35' = 'LPDDR5' }) + ' / form: ' + (Code $item.FormFactor @{ '8' = 'DIMM'; '12' = 'SODIMM'; '15' = 'FB-DIMM' })
    }
    foreach ($item in @(Read-Cim 'Win32_PhysicalMemoryArray' @('MemoryDevices', 'MaxCapacityEx', 'MemoryErrorCorrection'))) {
        (Fields $item ([ordered]@{ 'Firmware slot count' = 'MemoryDevices'; 'Maximum capacity KiB' = 'MaxCapacityEx'; 'Error correction code' = 'MemoryErrorCorrection' })) + ' / system DIMM records=' + $dimms.Count
    }
    'DIMM details and speed units follow SMBIOS; firmware may omit soldered memory or report unknown/zero fields'
}

Source 'Motherboard and firmware' {
    foreach ($item in $script:computer) { Fields $item ([ordered]@{ Manufacturer = 'Manufacturer'; Model = 'Model'; 'System type' = 'SystemType' }) }
    foreach ($item in @(Read-Cim 'Win32_BaseBoard' @('Manufacturer', 'Product', 'Version'))) {
        'Baseboard: ' + (Fields $item ([ordered]@{ Manufacturer = 'Manufacturer'; Product = 'Product'; Version = 'Version' }))
    }
    foreach ($item in @(Read-Cim 'Win32_BIOS' @('Manufacturer', 'SMBIOSBIOSVersion', 'ReleaseDate', 'SMBIOSMajorVersion', 'SMBIOSMinorVersion'))) {
        'BIOS: ' + (Fields $item ([ordered]@{ Manufacturer = 'Manufacturer'; Version = 'SMBIOSBIOSVersion'; Release = 'ReleaseDate'; 'SMBIOS major' = 'SMBIOSMajorVersion'; 'SMBIOS minor' = 'SMBIOSMinorVersion' }))
    }
    $secureBoot = Read-Registry 'HKLM:\SYSTEM\CurrentControlSet\Control\SecureBoot\State' 'UEFI Secure Boot registry'
    if ($secureBoot -and $null -ne $secureBoot.UEFISecureBootEnabled) { 'UEFI Secure Boot registry state (0=disabled, 1=enabled): ' + (Text $secureBoot.UEFISecureBootEnabled) }
    else { 'Firmware boot mode / Secure Boot state unavailable from readable registry' }
}

Source 'Disks' {
    $names = New-Object 'System.Collections.Generic.List[string]'
    foreach ($item in @(Read-Cim 'Win32_DiskDrive' @('Index', 'Model', 'Size', 'InterfaceType', 'MediaType', 'FirmwareRevision', 'BytesPerSector', 'Status'))) {
        $name = (Text $item.Model) + ' / ' + (GiB $item.Size)
        $names.Add($name)
        $name + ' / ' + (Fields $item ([ordered]@{ Index = 'Index'; Interface = 'InterfaceType'; Media = 'MediaType'; Firmware = 'FirmwareRevision'; 'Bytes per sector' = 'BytesPerSector'; Status = 'Status' }))
    }
    $script:summary.disks = @($names.ToArray())
    foreach ($item in @(Read-Cim 'MSFT_PhysicalDisk' @('DeviceId', 'FriendlyName', 'MediaType', 'BusType', 'Size', 'HealthStatus') 'root/Microsoft/Windows/Storage')) {
        'Storage provider: ' + (Fields $item ([ordered]@{ Index = 'DeviceId'; Model = 'FriendlyName'; 'Media code (3=HDD, 4=SSD)' = 'MediaType'; 'Bus type code' = 'BusType'; 'Health code' = 'HealthStatus' })) + ' / ' + (GiB $item.Size)
        'Storage bus: ' + (Code $item.BusType @{ '1' = 'SCSI'; '2' = 'ATAPI'; '3' = 'ATA'; '7' = 'USB'; '8' = 'RAID'; '9' = 'iSCSI'; '10' = 'SAS'; '11' = 'SATA'; '12' = 'SD'; '13' = 'MMC'; '14' = 'Virtual'; '15' = 'File-backed virtual'; '16' = 'Storage Spaces'; '17' = 'NVMe'; '18' = 'SCM'; '19' = 'UFS' })
    }
}

Source 'Volumes' {
    foreach ($item in @(Read-Cim 'Win32_LogicalDisk' @('DeviceID', 'DriveType', 'FileSystem', 'Size', 'FreeSpace') 'root/cimv2' 'DriveType=2 OR DriveType=3 OR DriveType=5 OR DriveType=6')) {
        (Fields $item ([ordered]@{ Drive = 'DeviceID'; 'Type code' = 'DriveType'; Filesystem = 'FileSystem' })) + ' / size ' + (GiB $item.Size) + ' / free ' + (GiB $item.FreeSpace -AllowZero)
    }
    'Local drive-letter volumes only; network shares, labels and user mount paths are omitted'
}

Source 'Network adapters' {
    foreach ($item in @(Read-Cim 'Win32_NetworkAdapter' @('Name', 'Manufacturer', 'AdapterType', 'Speed', 'NetEnabled', 'NetConnectionStatus', 'PhysicalAdapter', 'ServiceName') 'root/cimv2' 'PhysicalAdapter=True')) {
        Fields $item ([ordered]@{ Model = 'Name'; Manufacturer = 'Manufacturer'; Type = 'AdapterType'; 'Reported bits/s' = 'Speed'; Enabled = 'NetEnabled'; 'Connection status code' = 'NetConnectionStatus'; Driver = 'ServiceName' })
    }
    'Link speed is an adapter/provider report, not a measured Internet speed; MAC/IP addresses and SSIDs are omitted'
}

Source 'Displays' {
    foreach ($item in @(Read-Cim 'WmiMonitorID' @('ManufacturerName', 'UserFriendlyName', 'Active', 'WeekOfManufacture', 'YearOfManufacture') 'root/wmi')) {
        $vendor = -join @($item.ManufacturerName | Where-Object { $_ -ge 32 -and $_ -le 126 } | ForEach-Object { [char]$_ })
        $model = -join @($item.UserFriendlyName | Where-Object { $_ -ge 32 -and $_ -le 126 } | ForEach-Object { [char]$_ })
        'Monitor: ' + (Text $vendor) + ' / ' + (Text $model) + ' / ' + (Fields $item ([ordered]@{ Active = 'Active'; 'Manufacture week' = 'WeekOfManufacture'; 'Manufacture year' = 'YearOfManufacture' }))
    }
    foreach ($item in @(Read-Cim 'WmiMonitorBasicDisplayParams' @('MaxHorizontalImageSize', 'MaxVerticalImageSize', 'VideoInputType', 'Active') 'root/wmi')) {
        Fields $item ([ordered]@{ 'Width cm' = 'MaxHorizontalImageSize'; 'Height cm' = 'MaxVerticalImageSize'; 'Input code' = 'VideoInputType'; Active = 'Active' })
    }
    'Current display modes are reported under Graphics; EDID data can be unavailable on docks, remote sessions or virtual displays'
}

Source 'Audio' {
    foreach ($item in @(Read-Cim 'Win32_SoundDevice' @('Name', 'Manufacturer', 'Status'))) {
        Fields $item ([ordered]@{ Model = 'Name'; Manufacturer = 'Manufacturer'; Status = 'Status' })
    }
}

Source 'Battery' {
    foreach ($item in @(Read-Cim 'Win32_Battery' @('Name', 'Chemistry', 'DesignCapacity', 'FullChargeCapacity', 'EstimatedChargeRemaining', 'EstimatedRunTime', 'BatteryStatus'))) {
        Fields $item ([ordered]@{ Model = 'Name'; 'Chemistry code' = 'Chemistry'; 'Design mWh' = 'DesignCapacity'; 'Full charge mWh' = 'FullChargeCapacity'; 'Reported charge percent' = 'EstimatedChargeRemaining'; 'Reported runtime minutes' = 'EstimatedRunTime'; 'Status code' = 'BatteryStatus' })
    }
    'Firmware estimates only; zero capacities and runtime sentinels (71582788 or 4294967295) are unknown, not measured battery health'
}

Source 'Present devices' {
    foreach ($item in @(Read-Cim 'Win32_PnPEntity' @('Name', 'Manufacturer', 'PNPClass', 'Service', 'Status', 'ConfigManagerErrorCode', 'Present') 'root/cimv2' "Present=True AND (PNPClass='USB' OR PNPClass='HIDClass' OR PNPClass='Keyboard' OR PNPClass='Mouse' OR PNPClass='Bluetooth' OR PNPClass='Camera' OR PNPClass='Image' OR PNPClass='Media' OR PNPClass='AudioEndpoint' OR PNPClass='SCSIAdapter' OR PNPClass='HDC' OR PNPClass='SecurityDevices')")) {
        Fields $item ([ordered]@{ Class = 'PNPClass'; Model = 'Name'; Manufacturer = 'Manufacturer'; Driver = 'Service'; Status = 'Status'; 'Device error code' = 'ConfigManagerErrorCode' })
    }
    'Selected present input, USB, Bluetooth, camera, audio, storage and security devices; device identifiers and serial numbers omitted. This is not an exhaustive sensor scan'
}
