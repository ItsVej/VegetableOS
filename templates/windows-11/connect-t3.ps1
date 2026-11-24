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
        if (Test-Path -LiteralPath $destination) { throw "Incomplete installation at $destination" }
        $stage = Join-Path $root ([guid]::NewGuid().ToString())
        New-Item -ItemType Directory -Path $stage | Out-Null
        try {
            $archive = Join-Path $stage (Split-Path $tool.url -Leaf)
            Invoke-WebRequest -UseBasicParsing -Uri $tool.url -OutFile $archive
            if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ine $tool.sha256) {
                throw "SHA-256 mismatch for $($tool.name)"
            }
            $payload = Join-Path $stage 'payload'
            New-Item -ItemType Directory -Path $payload | Out-Null
            & "$env:SystemRoot\System32\tar.exe" -xf $archive -C $payload | Out-Null
            if ($LASTEXITCODE -ne 0) { throw "Could not extract $($tool.name)" }
            $entry = Join-Path $payload $tool.entry
            if (-not (Test-Path -LiteralPath $entry -PathType Leaf)) { throw "Missing $($tool.entry)" }
            if ((Split-Path $entry -Leaf) -ne "$($tool.name).exe") {
                Rename-Item -LiteralPath $entry -NewName "$($tool.name).exe"
            }
            Move-Item -LiteralPath $payload -Destination $destination
        } finally {
            Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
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
    & $t3 connect login --headless
} else {
    # T3 registers its service as a task in the signed-in Windows session.
    & $t3 up --connect --no-lan --yes | Out-Null
}
exit $LASTEXITCODE
