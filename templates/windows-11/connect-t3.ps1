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
} else {
    # OpenSSH can set USERDOMAIN to WORKGROUP, which Task Scheduler cannot resolve.
    $env:USERDOMAIN, $env:USERNAME = [Security.Principal.WindowsIdentity]::GetCurrent().Name -split '\\', 2
    & $t3 up --connect --no-lan --yes | Out-Null
}
exit $LASTEXITCODE
