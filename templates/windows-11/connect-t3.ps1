# Canopy sends this script over the workspace's SSH session as veg. The node
# replaces the tools placeholder with the pinned tools.json. Standard output
# carries only T3's own sign-in lines; Canopy accepts just the T3 device link.
param([Parameter(Mandatory)][ValidateSet('login', 'up')][string]$Stage)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$tools = @'
VEGETABLEOS_TOOLS
'@ | ConvertFrom-Json

# Git and T3 install for this user from the pinned upstream releases.
$root = Join-Path $env:LOCALAPPDATA 'VegetableOS\Tools'
New-Item -ItemType Directory -Path $root -Force | Out-Null
$paths = foreach ($tool in @($tools | Where-Object { $_.name -in 'git', 't3' })) {
    $destination = Join-Path $root "$($tool.name)-$($tool.version)"
    $executable = Join-Path (Split-Path (Join-Path $destination $tool.entry)) "$($tool.name).exe"
    if (-not (Test-Path -LiteralPath $executable -PathType Leaf)) {
        if (Test-Path -LiteralPath $destination) { throw "Incomplete $($tool.name) installation; remove it and retry" }
        # PowerShell names ignore case, so this must not reuse the validated Stage name.
        $staging = Join-Path $root ([guid]::NewGuid().ToString())
        New-Item -ItemType Directory -Path $staging | Out-Null
        try {
            $archive = Join-Path $staging (Split-Path $tool.url -Leaf)
            try {
                Invoke-WebRequest -UseBasicParsing -Uri $tool.url -OutFile $archive
            } catch {
                throw "Could not download $($tool.name)"
            }
            if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ine $tool.sha256) {
                throw "SHA-256 mismatch for $($tool.name)"
            }
            $payload = Join-Path $staging 'payload'
            New-Item -ItemType Directory -Path $payload | Out-Null
            # Windows PowerShell can turn native stderr into a terminating error under Stop.
            $ErrorActionPreference = 'Continue'
            & "$env:SystemRoot\System32\tar.exe" -xf $archive -C $payload 2>$null | Out-Null
            $extracted = $LASTEXITCODE
            $ErrorActionPreference = 'Stop'
            if ($extracted -ne 0) { throw "Could not extract $($tool.name)" }
            $entry = Join-Path $payload $tool.entry
            if (-not (Test-Path -LiteralPath $entry -PathType Leaf)) { throw "Missing $($tool.name) executable" }
            if ((Split-Path $entry -Leaf) -ne "$($tool.name).exe") {
                Rename-Item -LiteralPath $entry -NewName "$($tool.name).exe"
            }
            Move-Item -LiteralPath $payload -Destination $destination
        } finally {
            Remove-Item -LiteralPath $staging -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
    Split-Path $executable
}
# The T3 service task starts from the user environment, so Git stays on its PATH.
$previous = [Environment]::GetEnvironmentVariable('Path', 'User')
$updated = (@($paths) + @($previous -split ';' | Where-Object { $_ -and $_ -notin $paths })) -join ';'
if ($updated -ne $previous) { [Environment]::SetEnvironmentVariable('Path', $updated, 'User') }
$env:Path = (@($paths) + @($env:Path -split ';' | Where-Object { $_ -and $_ -notin $paths })) -join ';'
$pin = $tools | Where-Object name -eq 't3'
$t3 = Join-Path (Split-Path (Join-Path (Join-Path $root "t3-$($pin.version)") $pin.entry)) 't3.exe'

# Native error output stays on stderr instead of becoming a terminating error.
$ErrorActionPreference = 'Continue'
if ($Stage -eq 'login') {
    # Relay each line at once: Canopy shows the device link while T3 waits for approval.
    & $t3 connect login --headless | ForEach-Object { [Console]::Out.WriteLine($_); [Console]::Out.Flush() }
    exit $LASTEXITCODE
}

# OpenSSH can set USERDOMAIN to WORKGROUP, which Task Scheduler cannot resolve.
$env:USERDOMAIN, $env:USERNAME = [Security.Principal.WindowsIdentity]::GetCurrent().Name -split '\\', 2
# T3 renders its service task for a signed-in desktop. Its launcher repoints and
# re-registers this unit file on updates, so the S4U logon and boot trigger set
# here persist. S4U keeps T3's least-privilege token and stores no password.
$task = "t3code-$env:USERDOMAIN-$env:USERNAME"
$unit = Join-Path $env:LOCALAPPDATA 't3code\t3code-task.xml'
$desktop = '<LogonType>InteractiveToken</LogonType>'
$unattended = '<LogonType>S4U</LogonType>'

function Write-ServiceTask([string]$text) {
    # Keep a complete UTF-16LE unit file if setup stops during the write.
    $temporary = "$unit.$([guid]::NewGuid()).tmp"
    try {
        [IO.File]::WriteAllText($temporary, $text, [Text.Encoding]::Unicode)
        if ([IO.File]::Exists($unit)) {
            [IO.File]::Replace($temporary, $unit, [NullString]::Value)
        } else {
            [IO.File]::Move($temporary, $unit)
        }
    } finally {
        Remove-Item -LiteralPath $temporary -ErrorAction SilentlyContinue
    }
}

function Test-UnattendedTask([string]$text) {
    try { $definition = ([xml]$text).Task } catch { return $false }
    $principal = $definition.Principals.Principal
    $boot = $definition.Triggers.BootTrigger
    # Task Scheduler can omit the default RunLevel and Enabled values in its export.
    $principal.LogonType -eq 'S4U' -and $principal.RunLevel -in $null, 'LeastPrivilege' -and
        $null -ne $boot -and $boot.Enabled -ne 'false' -and $definition.Settings.Enabled -ne 'false'
}

function Get-UnattendedTask {
    $xml = (& schtasks.exe /Query /TN $task /XML 2>$null) -join "`n"
    if ($LASTEXITCODE -eq 0 -and (Test-UnattendedTask $xml)) { $xml }
}

# A newer T3 runtime from an in-app update counts; an older one waits for t3 up.
function Test-Pinned([string]$xml) {
    try {
        $running = [regex]::Match($xml, '\\runtime\\versions\\(\d+\.\d+\.\d+)\\t3\.exe').Groups[1].Value
        [version]$running -ge [version]$pin.version
    } catch { $false }
}

# T3 checks reachability through its relay account; nothing listens beyond loopback.
function Get-Connect {
    $out = (& $t3 connect status --json 2>$null) -join "`n"
    try { $status = $out.Substring($out.IndexOf('{')) | ConvertFrom-Json } catch { return 'waiting' }
    if ($status.reachability.status -eq 'reachable') { 'reachable' }
    elseif ($status.desired -and $status.linkMode -eq 'managed') { 'waiting' }
    else { 'off' }
}

# Read the registered task. The on-disk XML may already have been replaced by an interrupted t3 up.
$previous = Get-UnattendedTask
if ($previous -and (Test-Pinned $previous) -and (Get-Connect) -eq 'reachable') {
    $saved = Get-Content -LiteralPath $unit -Raw -ErrorAction SilentlyContinue
    if (-not (Test-UnattendedTask $saved)) {
        try { Write-ServiceTask $previous } catch {
            [Console]::Error.WriteLine('Unexpected T3 service task')
            exit 1
        }
    }
    exit 0
}

function Restore-ServiceTask([string]$fallback) {
    $saved = if ($previous) { $previous } else { $fallback }
    if ($saved) {
        Write-ServiceTask $saved
        & $t3 service restart 2>$null | Out-Null
    }
}

# T3 cannot start its desktop-session task while Windows is signed out, so this
# can fail after it has provisioned T3 Connect. The steps below start it instead.
& $t3 up --connect --no-lan --yes | Out-Null
$up = $LASTEXITCODE
$failed = if ($up) { $up } else { 1 }
if (-not (Test-Path -LiteralPath $unit -PathType Leaf)) {
    Restore-ServiceTask
    exit $failed
}
# A relay failure leaves T3 Connect off; restarting the service cannot help.
if ($up -and (Get-Connect) -eq 'off') {
    Restore-ServiceTask
    exit $up
}

try {
    $original = [IO.File]::ReadAllText($unit)
    $text = $original.Replace($desktop, $unattended)
    if (-not $text.Contains('<BootTrigger')) {
        $text = $text.Replace('  </Triggers>', "    <BootTrigger>`n      <Delay>PT30S</Delay>`n    </BootTrigger>`n  </Triggers>")
    }
    if (-not (Test-UnattendedTask $text)) {
        throw 'unexpected task'
    }
    if ($text -ne $original) { Write-ServiceTask $text }
} catch {
    Restore-ServiceTask
    [Console]::Error.WriteLine('Unexpected T3 service task')
    exit 1
}

# T3's own restart stops its launcher, registers the unit file and runs the task.
& $t3 service restart 2>$null | Out-Null
if ($LASTEXITCODE -ne 0 -or -not (Get-UnattendedTask)) {
    Restore-ServiceTask $original
    [Console]::Error.WriteLine('T3 service could not run without a desktop sign-in')
    exit 1
}

# The task also starts again each minute, so a slow first start still connects.
$deadline = (Get-Date).AddMinutes(3)
do {
    $connect = Get-Connect
    if ($connect -eq 'reachable') { exit 0 }
    if ($connect -eq 'off') { break }
    Start-Sleep -Seconds 5
} while ((Get-Date) -lt $deadline)
exit $failed
