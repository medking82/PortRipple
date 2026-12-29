#Requires -RunAsAdministrator
# Takes away what `install.ps1` added, found by name, so that it also works
# after the build folder is gone: the device, the driver packages and the
# certificates.
$ErrorActionPreference = 'Stop'

Get-PnpDevice -ErrorAction SilentlyContinue |
    Where-Object { $_.HardwareID -contains 'root\PortRippleHidKey' } |
    ForEach-Object { pnputil /remove-device $_.InstanceId }

# The published copies are oem*.inf; only ours names this hardware ID.
Get-ChildItem "$env:SystemRoot\INF\oem*.inf" |
    Where-Object { Select-String -Path $_.FullName -SimpleMatch 'root\PortRippleHidKey' -Quiet } |
    ForEach-Object { pnputil /delete-driver $_.Name /uninstall }

foreach ($store in 'Root', 'TrustedPublisher') {
    Get-ChildItem "Cert:\LocalMachine\$store" |
        Where-Object Subject -Like 'CN=PortRipple hidkey test *' |
        ForEach-Object {
            "removing $($_.Thumbprint) from LocalMachine\$store"
            Remove-Item $_.PSPath
        }
}
