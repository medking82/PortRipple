#Requires -RunAsAdministrator
# Installs the signed package: a restore point, the certificate (Root and
# TrustedPublisher of this computer), the driver and one virtual device. It does
# not touch test signing, Secure Boot or memory integrity. `uninstall.ps1`
# takes all of it away again.
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path "$PSScriptRoot\..\..\..").Path
$package = "$repo\target\hidkey-package"
$started = Get-Date
$failed = $false
Start-Transcript "$repo\target\hidkey-install.log" -Force | Out-Null
try {
    $inf = "$package\portripple_hidkey.inf"
    $certificate = [Security.Cryptography.X509Certificates.X509Certificate2]::new("$package\hidkey-test.cer")
    $signer = (Get-AuthenticodeSignature "$package\portripple_hidkey.cat").SignerCertificate
    if ($signer.Thumbprint -ne $certificate.Thumbprint) { throw 'The catalog is not signed by the certificate beside it.' }

    # Windows keeps one restore point a day by itself and may skip this one.
    & "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -Command @'
try { Checkpoint-Computer -Description 'Before PortRipple hidkey' -RestorePointType DEVICE_DRIVER_INSTALL } catch { "restore point failed: $_" }
Get-ComputerRestorePoint | Select-Object -Last 1 SequenceNumber, Description, CreationTime | Format-List
'@

    foreach ($store in 'Root', 'TrustedPublisher') {
        Import-Certificate -FilePath "$package\hidkey-test.cer" -CertStoreLocation "Cert:\LocalMachine\$store" | Out-Null
        "certificate $($certificate.Thumbprint) added to LocalMachine\$store"
    }

    pnputil /add-driver $inf
    if ($LASTEXITCODE -notin 0, 3010) { throw "pnputil failed: $LASTEXITCODE" }

    Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;

public static class RootDevice {
    [StructLayout(LayoutKind.Sequential)]
    struct DevInfo { public int Size; public Guid Class; public int Instance; public IntPtr Reserved; }

    [DllImport("setupapi.dll", SetLastError = true)]
    static extern IntPtr SetupDiCreateDeviceInfoList(ref Guid cls, IntPtr window);
    [DllImport("setupapi.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern bool SetupDiCreateDeviceInfoW(IntPtr set, string name, ref Guid cls, string description, IntPtr window, int flags, ref DevInfo info);
    [DllImport("setupapi.dll", SetLastError = true)]
    static extern bool SetupDiSetDeviceRegistryPropertyW(IntPtr set, ref DevInfo info, int property, byte[] value, int size);
    [DllImport("setupapi.dll", SetLastError = true)]
    static extern bool SetupDiCallClassInstaller(int function, IntPtr set, ref DevInfo info);
    [DllImport("setupapi.dll")]
    static extern bool SetupDiDestroyDeviceInfoList(IntPtr set);
    [DllImport("newdev.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern bool UpdateDriverForPlugAndPlayDevicesW(IntPtr window, string hardwareId, string inf, int flags, out bool reboot);

    static void Check(bool ok, string step) {
        if (!ok) throw new Win32Exception(Marshal.GetLastWin32Error(), step + ": error 0x" + Marshal.GetLastWin32Error().ToString("x8"));
    }

    public static void Create(string hardwareId) {
        Guid hid = new Guid("745a17a0-74d3-11d0-b6fe-00a0c90f57da");
        IntPtr set = SetupDiCreateDeviceInfoList(ref hid, IntPtr.Zero);
        Check(set != new IntPtr(-1), "device list");
        try {
            DevInfo info = new DevInfo();
            info.Size = Marshal.SizeOf(info);
            // 1: DICD_GENERATE_ID. 1: SPDRP_HARDWAREID. 0x19: DIF_REGISTERDEVICE.
            Check(SetupDiCreateDeviceInfoW(set, "HIDClass", ref hid, null, IntPtr.Zero, 1, ref info), "create device");
            byte[] ids = System.Text.Encoding.Unicode.GetBytes(hardwareId + "\0\0");
            Check(SetupDiSetDeviceRegistryPropertyW(set, ref info, 1, ids, ids.Length), "hardware id");
            Check(SetupDiCallClassInstaller(0x19, set, ref info), "register device");
        } finally {
            SetupDiDestroyDeviceInfoList(set);
        }
    }

    public static bool Install(string hardwareId, string inf) {
        bool reboot;
        Check(UpdateDriverForPlugAndPlayDevicesW(IntPtr.Zero, hardwareId, inf, 0, out reboot), "install driver");
        return reboot;
    }
}
'@

    $id = 'root\PortRippleHidKey'
    $present = Get-PnpDevice -ErrorAction SilentlyContinue | Where-Object { $_.HardwareID -contains $id }
    if (-not $present) { [RootDevice]::Create($id) }
    "reboot required: $([RootDevice]::Install($id, $inf))"

    Start-Sleep -Seconds 3
    $device = Get-PnpDevice | Where-Object { $_.HardwareID -contains $id } | Select-Object -First 1
    "device $($device.InstanceId): $($device.Status), problem $($device.Problem)"
    if ($device.Status -ne 'OK') { throw 'The device did not start.' }
    'INSTALLED. The virtual security key is running.'
} catch {
    "FAILED: $_"
    $failed = $true
} finally {
    Stop-Transcript | Out-Null
    # What tells why a driver was refused, did not load or did not reach the
    # pipe. It goes to a file: on the screen it only buries the result.
    & {
        '--- driver log'
        Get-ChildItem "$env:SystemRoot\ServiceProfiles\LocalService\AppData\Local\Temp", "$env:SystemRoot\SystemTemp", "$env:SystemRoot\Temp" -Filter portripple-hidkey-driver.log -ErrorAction SilentlyContinue |
            ForEach-Object { $_.FullName; Get-Content $_.FullName -Tail 60 }
        '--- setupapi.dev.log'
        Get-Content "$env:SystemRoot\INF\setupapi.dev.log" -Tail 400 | Select-String 'portripple|PortRippleHidKey|sig:|!!!'
        '--- code integrity and driver framework events'
        foreach ($log in 'Microsoft-Windows-CodeIntegrity/Operational', 'Microsoft-Windows-DriverFrameworks-UserMode/Operational') {
            Get-WinEvent -FilterHashtable @{ LogName = $log; StartTime = $started } -MaxEvents 40 -ErrorAction SilentlyContinue |
                Format-List TimeCreated, Id, Message
        }
    } | Out-File "$repo\target\hidkey-diagnostics.log" -Encoding utf8
    "details: $repo\target\hidkey-install.log and hidkey-diagnostics.log"
}
if ($failed) { exit 1 }
