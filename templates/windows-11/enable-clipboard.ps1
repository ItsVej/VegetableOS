# Canopy sends this over the workspace's SSH session as veg, an administrator, the first
# time its Desktop tab finds no guest agent. It installs the SPICE agent, which shares the
# clipboard and pointer with the console, and the driver for the port the agent uses.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$packages = @(
    @{
        url = 'https://fedorapeople.org/groups/virt/virtio-win/direct-downloads/archive-virtio/virtio-win-0.1.285-1/virtio-win-gt-x64.msi'
        sha256 = 'fafd93cb12b8a5df2668d3459d8b5589e7195a28424f9a40e16b50f462cf8fab'
        options = @('ADDLOCAL=FE_vioserial_driver')
        installed = { Get-PnpDevice -PresentOnly -Status OK -ErrorAction SilentlyContinue | Where-Object InstanceId -like '*\VIOSERIALPORT\*' }
    },
    @{
        url = 'https://www.spice-space.org/download/windows/vdagent/vdagent-win-0.10.0/spice-vdagent-x64-0.10.0.msi'
        sha256 = '77629435705bc27dd7d2525e9d2084f72dbab5fdbf310e812f91332fe18d00eb'
        options = @()
        installed = { Get-CimInstance Win32_Service | Where-Object PathName -like '*vdservice.exe*' }
    }
)
$staging = Join-Path $env:TEMP "vegetableos-$([guid]::NewGuid())"
New-Item -ItemType Directory -Path $staging | Out-Null
try {
    foreach ($package in $packages) {
        if (& $package.installed) { continue }
        $file = Join-Path $staging (Split-Path $package.url -Leaf)
        # Invoke-WebRequest names itself a browser, and gets a page that asks for a person.
        & "$env:SystemRoot\System32\curl.exe" --fail --silent --location --retry 3 --output $file $package.url
        if ($LASTEXITCODE) { throw "Could not download $(Split-Path $file -Leaf)" }
        if ((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash -ine $package.sha256) {
            throw "SHA-256 mismatch for $(Split-Path $file -Leaf)"
        }
        $arguments = @('/i', "`"$file`"", '/qn', '/norestart') + $package.options
        $install = Start-Process -FilePath "$env:SystemRoot\System32\msiexec.exe" -ArgumentList $arguments -Wait -PassThru
        # 3010: installed, with a restart suggested.
        if ($install.ExitCode -notin 0, 3010) { throw "Windows Installer failed with $($install.ExitCode)" }
    }
    $agent = Get-CimInstance Win32_Service | Where-Object PathName -like '*vdservice.exe*'
    if (-not $agent) { throw 'The SPICE agent is not installed' }
    # It stops when it starts before its port exists.
    Set-Service -Name $agent.Name -StartupType Automatic
    Restart-Service -Name $agent.Name -Force
} finally {
    Remove-Item -LiteralPath $staging -Recurse -Force -ErrorAction SilentlyContinue
}
