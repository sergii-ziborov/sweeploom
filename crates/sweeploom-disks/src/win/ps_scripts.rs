//! The constant PowerShell templates, one per operation. Owner: D2.
//!
//! Templates never contain request data: every parameter arrives in an `SL_*`
//! environment variable that the helper validated in Rust. Every script starts with
//! strict mode and a prologue that finds the disk again by number, identity and size and
//! the partition by offset and size, and throws if anything moved. Facts go back to the
//! helper as `@@` JSON lines; every other line is a log line.

use crate::model_ops::{OpKind, RepairMode};

/// Strict mode, the system modules loaded by absolute path under `C:\Windows\System32\WindowsPowerShell\v1.0` (so command
/// lookup never auto-loads a module of the same name from elsewhere), and the `Emit`
/// function. Every template starts with it.
pub const STRICT: &str = "$ErrorActionPreference = 'Stop'; Set-StrictMode -Version 2
$ProgressPreference = 'SilentlyContinue'
foreach ($m in @('Microsoft.PowerShell.Utility', 'Microsoft.PowerShell.Management', 'Storage')) { Import-Module ($PSHOME + '\\Modules\\' + $m + '\\' + $m + '.psd1') }
function Emit($o) { Write-Output ('@@' + (ConvertTo-Json -Compress -Depth 4 $o)) }
";

/// Find the disk again; refuse when its identity or size changed.
pub const DISK_PROLOGUE: &str = "$d = Get-Disk -Number ([uint32]$env:SL_DISK)
$id = if ($env:SL_STYLE -eq 'gpt') { ([string]$d.Guid -replace '[{}]', '').ToLower() } else { 'mbr:{0:x8}' -f [uint32]$d.Signature }
if ($id -ne $env:SL_DISK_ID -or [uint64]$d.Size -ne [uint64]$env:SL_DISK_SIZE) { throw 'disk changed' }
";

/// Shared prologue: strict mode, then resolve the target disk and partition and refuse if it moved.
pub const PROLOGUE: &str = "$p = @(Get-Partition -DiskNumber $d.Number | Where-Object { $_.Offset -eq [uint64]$env:SL_OFFSET -and $_.Size -eq [uint64]$env:SL_SIZE })
if ($p.Count -ne 1) { throw 'partition moved' }
$p = $p[0]
";

/// `Repair-Volume -Scan`.
pub const CHECK: &str = "$v = $p | Get-Volume
$r = Repair-Volume -ObjectId $v.ObjectId -Scan
Emit @{ kind = 'result'; text = [string]$r }
";

/// `Repair-Volume -SpotFix`.
pub const SPOT_FIX: &str = "$v = $p | Get-Volume
$r = Repair-Volume -ObjectId $v.ObjectId -SpotFix
Emit @{ kind = 'result'; text = [string]$r }
";

/// Mark the volume dirty so Windows checks it at the next start.
pub const AT_RESTART: &str =
    "if ([string]$p.DriveLetter -ne $env:SL_LETTER) { throw 'letter changed' }
$fsutil = Join-Path $env:SystemRoot 'System32\\fsutil.exe'
& $fsutil dirty set ($env:SL_LETTER + ':')
if ($LASTEXITCODE -ne 0) { throw 'fsutil failed' }
";

/// `Optimize-Volume` in the mode of `SL_MODE`, with verbose percent lines.
pub const OPTIMIZE: &str = "$v = $p | Get-Volume
switch ($env:SL_MODE) {
  'analyze' { Optimize-Volume -ObjectId $v.ObjectId -Analyze -Verbose 4>&1 | ForEach-Object { [string]$_ } }
  'defrag' { Optimize-Volume -ObjectId $v.ObjectId -Defrag -Verbose 4>&1 | ForEach-Object { [string]$_ } }
  'retrim' { Optimize-Volume -ObjectId $v.ObjectId -ReTrim -Verbose 4>&1 | ForEach-Object { [string]$_ } }
  default { throw 'unknown mode' }
}
";

/// Format the partition `$p` with `SL_FS`, `SL_LABEL`, `SL_FULL` and `SL_UNIT`.
pub const FORMAT_P: &str = "$fa = @{ Partition = $p; FileSystem = $env:SL_FS; NewFileSystemLabel = $env:SL_LABEL; Full = ($env:SL_FULL -eq '1'); Confirm = $false }
if ($env:SL_UNIT) { $fa.AllocationUnitSize = [uint32]$env:SL_UNIT }
Format-Volume @fa | Out-Null
";

/// Before Format or Delete: ask Windows itself. Refuse a boot or system partition, and a
/// partition the plan saw without a volume (`SL_RAW`) that has a file system after all.
pub const NOT_IN_USE: &str = "if ($p.IsBoot -or $p.IsSystem) { throw 'protected partition' }
if ($env:SL_RAW -eq '1') { $v = @($p | Get-Volume -ErrorAction SilentlyContinue); if ($v.Count -gt 0 -and $v[0].FileSystem) { throw 'partition has a volume' } }
";

/// `Remove-Partition`.
pub const DELETE: &str = "Remove-Partition -InputObject $p -Confirm:$false
";

/// Refuse when anything overlaps the new extent, then create the partition as `$p`.
pub const NEW_PARTITION: &str = "$o = [uint64]$env:SL_OFFSET; $s = [uint64]$env:SL_SIZE
foreach ($q in @(Get-Partition -DiskNumber $d.Number)) { if ($q.Offset -lt ($o + $s) -and ($q.Offset + $q.Size) -gt $o) { throw 'space taken' } }
$p = New-Partition -DiskNumber $d.Number -Offset $o -Size $s
";

/// Give the new partition its letter when one was chosen.
pub const ADD_LETTER: &str = "if ($env:SL_LETTER) { Add-PartitionAccessPath -InputObject $p -AccessPath ($env:SL_LETTER + ':\\') }
";

/// `Resize-Partition` inside the bounds Windows reports right now.
pub const RESIZE: &str = "$n = [uint64]$env:SL_NEW_SIZE
$b = Get-PartitionSupportedSize -InputObject $p
if ($n -lt $b.SizeMin -or $n -gt $b.SizeMax) { throw 'size out of bounds' }
Resize-Partition -InputObject $p -Size $n -Confirm:$false
";

/// Set or remove the drive letter.
pub const LETTER: &str = "if ($env:SL_LETTER) { Set-Partition -InputObject $p -NewDriveLetter $env:SL_LETTER }
else { foreach ($a in @($p.AccessPaths)) { if ($a -match '^[A-Za-z]:\\\\$') { Remove-PartitionAccessPath -InputObject $p -AccessPath $a -Confirm:$false } } }
";

/// `Set-Volume -NewFileSystemLabel`.
pub const LABEL: &str = "Set-Volume -Partition $p -NewFileSystemLabel $env:SL_LABEL
";

/// The exact resize bounds of `$p`.
pub const SUPPORTED: &str = "$b = Get-PartitionSupportedSize -InputObject $p
Emit @{ kind = 'supported'; offset = [uint64]$p.Offset; size = [uint64]$p.Size; min = [uint64]$b.SizeMin; max = [uint64]$b.SizeMax }
";

/// Reliability counters, BitLocker state and resize bounds of every partition.
pub const ANALYZE: &str = "$pd = @(Get-PhysicalDisk | Where-Object { $_.DeviceId -eq [string]$d.Number })
if ($pd.Count -eq 1) {
  $c = $pd[0] | Get-StorageReliabilityCounter
  if ($c) { Emit @{ kind = 'counters'; temperature_max = $c.TemperatureMax; power_on_hours = $c.PowerOnHours; wear = $c.Wear; read_corrected = $c.ReadErrorsCorrected; read_uncorrected = $c.ReadErrorsUncorrected; write_corrected = $c.WriteErrorsCorrected; write_uncorrected = $c.WriteErrorsUncorrected; start_stop = $c.StartStopCycleCount; load_unload = $c.LoadUnloadCycleCount } }
}
try { Import-Module ($PSHOME + '\\Modules\\BitLocker\\BitLocker.psd1') -WarningAction SilentlyContinue } catch { Write-Output 'BitLocker module not found' }
foreach ($q in @(Get-Partition -DiskNumber $d.Number)) {
  try { $b = Get-PartitionSupportedSize -InputObject $q; Emit @{ kind = 'supported'; offset = [uint64]$q.Offset; size = [uint64]$q.Size; min = [uint64]$b.SizeMin; max = [uint64]$b.SizeMax } } catch { Write-Output ('No bounds for partition ' + $q.PartitionNumber) }
  if ([int][char]$q.DriveLetter -ne 0) {
    try { $bl = Get-BitLockerVolume -MountPoint ([string]$q.DriveLetter + ':'); Emit @{ kind = 'bitlocker'; letter = [string]$q.DriveLetter; protection = [int]$bl.ProtectionStatus; lock = [int]$bl.LockStatus } } catch { Write-Output 'BitLocker state not readable' }
  }
}
";

/// Copy the source disk to an independently revalidated physical destination.
pub const CLONE: &str = r#"$dest = Get-Disk -Number ([uint32]$env:SL_DEST)
$destId = if ($env:SL_DEST_STYLE -eq 'gpt') { ([string]$dest.Guid -replace '[{}]', '').ToLower() } elseif ($env:SL_DEST_STYLE -eq 'mbr') { 'mbr:{0:x8}' -f [uint32]$dest.Signature } else { $serial = ([string]$dest.SerialNumber).Trim(); if ($serial.Length -eq 0) { $serial = 'disk' + [string]$dest.Number }; 'raw:' + $serial }
if ($destId -ne $env:SL_DEST_ID -or [uint64]$dest.Size -ne [uint64]$env:SL_DEST_SIZE) { throw 'destination changed' }
if ($dest.Number -eq $d.Number -or $dest.IsBoot -or $dest.IsSystem -or $dest.IsOffline -or $dest.IsReadOnly -or $dest.BusType -eq 'Virtual') { throw 'protected destination' }
if ([uint64]$dest.Size -lt [uint64]$env:SL_DISK_SIZE) { throw 'destination too small' }
$sourceStream = $null
$destStream = $null
$offline = $false
try {
  Set-Disk -Number $dest.Number -IsOffline $true
  $offline = $true
  $sourcePath = '\\.\PhysicalDrive' + [string]$d.Number
  $destPath = '\\.\PhysicalDrive' + [string]$dest.Number
  $sourceStream = [System.IO.FileStream]::new($sourcePath, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]::ReadWrite)
  $destStream = [System.IO.FileStream]::new($destPath, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Write, [System.IO.FileShare]::None)
  $buffer = [byte[]]::new((8 * 1024 * 1024))
  $total = [uint64]$env:SL_DISK_SIZE
  $done = [uint64]0
  $report = [uint64](64 * 1024 * 1024)
  $next = $report
  while ($done -lt $total) {
    $want = [int][Math]::Min([uint64]$buffer.Length, $total - $done)
    $read = $sourceStream.Read($buffer, 0, $want)
    if ($read -le 0) { throw 'source ended early' }
    $destStream.Write($buffer, 0, $read)
    $done = $done + [uint64]$read
    if ($done -ge $next -or $done -eq $total) {
      Emit @{ kind = 'clone_progress'; done = $done; total = $total }
      $next = $done + $report
    }
  }
  $destStream.Flush($true)
}
finally {
  if ($destStream) { $destStream.Dispose() }
  if ($sourceStream) { $sourceStream.Dispose() }
  if ($offline) { Set-Disk -Number $dest.Number -IsOffline $false }
}
"#;

/// Every template body, for tests.
pub const BODIES: [&str; 16] = [
    DISK_PROLOGUE,
    PROLOGUE,
    NOT_IN_USE,
    CHECK,
    SPOT_FIX,
    AT_RESTART,
    OPTIMIZE,
    FORMAT_P,
    DELETE,
    NEW_PARTITION,
    ADD_LETTER,
    RESIZE,
    LETTER,
    LABEL,
    ANALYZE,
    CLONE,
];

/// The whole script for `op`: strict mode, the prologue, the body. Built only from the
/// constants above.
#[must_use]
pub fn script_for(op: &OpKind) -> String {
    let parts: &[&str] = match op {
        OpKind::Check
        | OpKind::Repair {
            mode: RepairMode::Scan,
        } => &[DISK_PROLOGUE, PROLOGUE, CHECK],
        OpKind::Repair {
            mode: RepairMode::SpotFix,
        } => &[DISK_PROLOGUE, PROLOGUE, SPOT_FIX],
        OpKind::Repair {
            mode: RepairMode::AtRestart,
        } => &[DISK_PROLOGUE, PROLOGUE, AT_RESTART],
        OpKind::Optimize { .. } => &[DISK_PROLOGUE, PROLOGUE, OPTIMIZE],
        OpKind::Format { .. } => &[DISK_PROLOGUE, PROLOGUE, NOT_IN_USE, FORMAT_P],
        OpKind::Delete => &[DISK_PROLOGUE, PROLOGUE, NOT_IN_USE, DELETE],
        OpKind::NewVolume { .. } => &[DISK_PROLOGUE, NEW_PARTITION, FORMAT_P, ADD_LETTER],
        OpKind::Resize { .. } => &[DISK_PROLOGUE, PROLOGUE, RESIZE],
        OpKind::SetLetter { .. } => &[DISK_PROLOGUE, PROLOGUE, LETTER],
        OpKind::SetLabel { .. } => &[DISK_PROLOGUE, PROLOGUE, LABEL],
        OpKind::Analyze => &[DISK_PROLOGUE, ANALYZE],
        OpKind::Clone { .. } => &[DISK_PROLOGUE, CLONE],
    };
    let mut script = STRICT.to_owned();
    for part in parts {
        script.push_str(part);
    }
    script
}

/// The script that reads the exact resize bounds of the target partition.
#[must_use]
pub fn supported_script() -> String {
    [STRICT, DISK_PROLOGUE, PROLOGUE, SUPPORTED].concat()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Extent;
    use crate::model_ops::{FsChoice, OptimizeMode};

    fn every_op() -> Vec<OpKind> {
        vec![
            OpKind::Check,
            OpKind::Repair {
                mode: RepairMode::Scan,
            },
            OpKind::Repair {
                mode: RepairMode::SpotFix,
            },
            OpKind::Repair {
                mode: RepairMode::AtRestart,
            },
            OpKind::Optimize {
                mode: OptimizeMode::Defrag,
            },
            OpKind::Format {
                fs: FsChoice::Ntfs,
                label: "x".into(),
                quick: true,
                unit: None,
            },
            OpKind::Delete,
            OpKind::NewVolume {
                extent: Extent::new(0, 1),
                fs: FsChoice::ExFat,
                label: "x".into(),
                letter: None,
            },
            OpKind::Resize { new_size: 1 },
            OpKind::SetLetter { letter: None },
            OpKind::SetLabel { label: "x".into() },
            OpKind::Analyze,
            OpKind::Clone { destination: None },
        ]
    }

    #[test]
    fn every_script_starts_strict_and_finds_the_disk_again() {
        for op in every_op() {
            let script = script_for(&op);
            assert!(
                script.starts_with("$ErrorActionPreference = 'Stop'; Set-StrictMode -Version 2")
            );
            assert!(script.contains("throw 'disk changed'"), "{op:?}");
            assert!(
                !script.contains("\n\n"),
                "a blank line ends the block: {op:?}"
            );
            let destroys = matches!(op, OpKind::Format { .. } | OpKind::Delete);
            assert_eq!(script.contains("'protected partition'"), destroys, "{op:?}");
            let moved = script.contains("throw 'partition moved'");
            let free = matches!(
                op,
                OpKind::NewVolume { .. } | OpKind::Analyze | OpKind::Clone { .. }
            );
            assert_eq!(moved, !free, "{op:?}");
        }
        assert!(script_for(&every_op()[7]).contains("throw 'space taken'"));
        assert!(supported_script().contains("Get-PartitionSupportedSize"));
    }

    #[test]
    fn templates_read_only_validated_variables() {
        for body in BODIES.iter().chain([STRICT, SUPPORTED].iter()) {
            for banned in [
                "$(",
                "Invoke-Expression",
                "iex ",
                "-Force",
                "Start-Process",
                "Dismount",
            ] {
                assert!(!body.contains(banned), "{banned} in {body}");
            }
            for (at, _) in body.match_indices("$env:") {
                let name: String = body[at + 5..]
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                assert!(name.starts_with("SL_") || name == "SystemRoot", "{name}");
            }
        }
    }

    #[test]
    fn each_operation_runs_its_own_cmdlet() {
        let ops = every_op();
        let want = [
            "-Scan",
            "-Scan",
            "-SpotFix",
            "dirty set",
            "-Defrag",
            "Format-Volume @fa",
            "Remove-Partition",
            "New-Partition",
            "Resize-Partition",
            "Set-Partition",
            "Set-Volume",
            "Get-StorageReliabilityCounter",
            "FileStream",
        ];
        for (op, cmdlet) in ops.iter().zip(want) {
            assert!(script_for(op).contains(cmdlet), "{op:?} lacks {cmdlet}");
        }
        assert!(!script_for(&ops[6]).contains("Format-Volume"));
        assert!(script_for(&ops[8]).contains("size out of bounds"));
    }

    #[test]
    fn clone_revalidates_both_disks_and_streams_bounded_chunks() {
        let script = script_for(&OpKind::Clone { destination: None });
        assert!(script.contains("Get-Disk -Number ([uint32]$env:SL_DEST)"));
        assert!(script.contains("throw 'protected destination'"));
        assert!(script.contains("throw 'destination changed'"));
        assert!(script.contains("throw 'destination too small'"));
        assert!(script.contains("FileStream"));
        assert!(script.contains("Flush"));
        assert!(script.contains("Set-Disk -Number $dest.Number -IsOffline $true"));
        assert!(script.contains("clone_progress"));
        assert!(script.contains("8 * 1024 * 1024"));
        assert!(script.contains("64 * 1024 * 1024"));
        assert!(!script.contains("partition moved"));
    }
}
