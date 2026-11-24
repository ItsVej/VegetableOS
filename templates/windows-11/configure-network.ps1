# Runs as SYSTEM during Windows Setup, from the workspace's read-only setup disc.
$ErrorActionPreference = 'Stop'
$settings = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'network.json') -Raw | ConvertFrom-Json
New-ItemProperty -Path 'HKLM:\SYSTEM\Setup' -Name UnattendFile -PropertyType String -Value (Join-Path $PSScriptRoot 'Autounattend.xml') -Force | Out-Null

function Get-WorkspaceAdapter {
    Get-NetAdapter -Physical -ErrorAction SilentlyContinue | Where-Object InterfaceDescription -Like '*VirtIO*'
}

Start-Transcript -Path "$env:WINDIR\Temp\vegetableos-network.log" -Force | Out-Null
try {
    if (-not (Get-WorkspaceAdapter)) {
        $driver = Get-Volume | Where-Object { $_.DriveLetter } |
            ForEach-Object { '{0}:\NetKVM\w11\amd64\netkvm.inf' -f $_.DriveLetter } |
            Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } |
            Select-Object -First 1
        if (-not $driver) { throw 'Signed NetKVM driver disc is missing.' }
        & "$env:WINDIR\System32\pnputil.exe" /add-driver $driver /install
        if ($LASTEXITCODE -notin 0, 3010) { throw "NetKVM installation failed with code $LASTEXITCODE." }
    }

    for ($attempt = 0; $attempt -lt 30; $attempt++) {
        $adapters = @(Get-WorkspaceAdapter)
        if ($adapters.Count -eq 1) { break }
        Start-Sleep -Seconds 1
    }
    if ($adapters.Count -ne 1) { throw 'Expected exactly one VirtIO workspace adapter.' }
    $index = $adapters[0].ifIndex
    Set-NetIPInterface -InterfaceIndex $index -AddressFamily IPv4 -Dhcp Disabled
    if (-not (Get-NetIPAddress -InterfaceIndex $index -AddressFamily IPv4 -IPAddress $settings.address -ErrorAction SilentlyContinue)) {
        New-NetIPAddress -InterfaceIndex $index -IPAddress $settings.address -PrefixLength 32 | Out-Null
    }
    $gateway = '10.231.0.1'
    $routes = Get-NetRoute -InterfaceIndex $index -AddressFamily IPv4 -ErrorAction SilentlyContinue
    if (-not ($routes | Where-Object { $_.DestinationPrefix -eq "$gateway/32" -and $_.NextHop -eq '0.0.0.0' })) {
        New-NetRoute -InterfaceIndex $index -DestinationPrefix "$gateway/32" -NextHop 0.0.0.0 | Out-Null
    }
    if (-not ($routes | Where-Object { $_.DestinationPrefix -eq '0.0.0.0/0' -and $_.NextHop -eq $gateway })) {
        New-NetRoute -InterfaceIndex $index -DestinationPrefix '0.0.0.0/0' -NextHop $gateway | Out-Null
    }
    Set-DnsClientServerAddress -InterfaceIndex $index -ServerAddresses 1.1.1.1,9.9.9.9
} catch {
    Write-Host "Automatic IPv4 setup failed. $($_.Exception.Message)"
} finally {
    Stop-Transcript | Out-Null
}
