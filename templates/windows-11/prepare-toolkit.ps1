# Run only during managed first sign-in or explicit recovery as elevated veg.
$ErrorActionPreference = 'Stop'
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$principal = [Security.Principal.WindowsPrincipal]::new($identity)
if ($identity.Name -ine "$env:COMPUTERNAME\veg" -or
    -not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Run toolkit preparation in elevated PowerShell as veg.'
}

. (Join-Path $PSScriptRoot 'tool-path.ps1')
$legacyRoot = Join-Path $env:ProgramFiles 'VegetableOS\Tools'
$registry = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey('SYSTEM\CurrentControlSet\Control\Session Manager\Environment', $true)
try {
    $raw = $registry.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    $legacy = @()
    $kept = @(foreach ($directory in ($raw -split ';')) {
        $expanded = [Environment]::ExpandEnvironmentVariables($directory)
        if ($expanded -ieq $legacyRoot -or $expanded.StartsWith("$legacyRoot\", [StringComparison]::OrdinalIgnoreCase)) {
            $legacy += $expanded
        } else { $directory }
    })
    if ($legacy.Count) {
        $root = Join-Path $env:LOCALAPPDATA 'VegetableOS\Tools'
        New-Item -ItemType Directory -Path $root -Force | Out-Null
        if (-not ('VegetableOS.EnvironmentChange' -as [type])) {
            Add-Type -Namespace VegetableOS -Name EnvironmentChange -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("user32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
public static extern IntPtr SendMessageTimeout(IntPtr window, uint message, IntPtr wParam, string lParam,
    uint flags, uint milliseconds, out IntPtr result);
'@
        }
        # Publish fallbacks first so an interrupted setup never loses the old paths.
        Set-ToolkitPath $root 'User' $legacy @() -Append
        $registry.SetValue('Path', ($kept -join ';'), $registry.GetValueKind('Path'))
        $result = [IntPtr]::Zero
        [VegetableOS.EnvironmentChange]::SendMessageTimeout([IntPtr]0xffff, 0x1a, [IntPtr]::Zero,
            'Environment', 2, 1000, [ref]$result) | Out-Null
    }
} finally {
    $registry.Dispose()
}

# Several upstream executables use the Visual C++ runtime, including DuckDB.
$runtime = Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64' -ErrorAction SilentlyContinue
if ($runtime.Installed -eq 1 -and [version]($runtime.Version -replace '^v', '') -ge [version]'14.52.37029.0') { return }
$stage = Join-Path $env:ProgramFiles "VegetableOS\Runtime-$([guid]::NewGuid())"
New-Item -ItemType Directory -Path $stage | Out-Null
try {
    $ProgressPreference = 'SilentlyContinue'
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    $installer = Join-Path $stage 'VC_redist.x64.exe'
    $url = 'https://download.visualstudio.microsoft.com/download/pr/78d061c5-9ef3-42ab-98ed-3309d1095dc4/9C02C9ED120F671B900E6B9471D890E3B2414117A7E53F4AE2E855466FA2B7C9/VC_redist.x64.exe'
    $sha256 = '9c02c9ed120f671b900e6b9471d890e3b2414117a7e53f4ae2e855466fa2b7c9'
    Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $installer -TimeoutSec 60
    if ((Get-FileHash -LiteralPath $installer -Algorithm SHA256).Hash -ine $sha256) {
        throw 'SHA-256 mismatch for the Visual C++ Redistributable.'
    }
    $process = Start-Process -FilePath $installer -ArgumentList '/install', '/quiet', '/norestart' -Wait -PassThru
    if ($process.ExitCode -notin 0, 3010) { throw "Visual C++ Redistributable exited with code $($process.ExitCode)." }
} finally {
    Remove-Item -LiteralPath $stage -Recurse -Force
}
