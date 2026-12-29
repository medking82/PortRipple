# Virtual security key for Windows (experiment)

A UMDF 2 driver, written in Rust, that shows Windows a FIDO HID device
(usage page `0xF1D0`, usage 1, 64-byte reports). It moves the reports over the
pipe `\\.\pipe\portripple-hidkey`; `portripple hidkey-stub` answers
`CTAPHID_INIT` and `authenticatorGetInfo` for now, and denies the rest.

The pipe is open to the person who started the program and to user-mode driver
hosts. The driver only talks to a program of the console session.

Only for your own test computer: the package is signed by a certificate made on
that computer, which no other computer trusts.

## Kit

Nothing of the Windows Driver Kit is installed. Unpack these NuGet packages
into `target\hidkey-kit\<package id>`, the WDK and SDK with the same version:
`Microsoft.Windows.WDK.x64`, `Microsoft.Windows.SDK.cpp`,
`Microsoft.Windows.SDK.cpp.x64` and `libclang.runtime.win-x64`. Then make
`target\hidkey-kit\root` from the `c` folder of the two first, with the `um`,
`ucrt` and `ucrt_enclave` libraries of the third in `Lib\<version>\<name>\x64`.
It also needs Rust and the C++ build tools of Visual Studio.

## Steps

```powershell
.\deploy\windows\hidkey\build.ps1
.\deploy\windows\hidkey\sign.ps1
.\deploy\windows\hidkey\install.ps1    # as administrator
portripple hidkey-stub                 # as yourself
.\deploy\windows\hidkey\uninstall.ps1  # as administrator
```

**It does not start yet.** On Windows 11 build 26300 with memory integrity on,
the package installs, but Code Integrity refuses the DLL in `WUDFHost.exe`
(event 3004, invalid root certificate) and the device reports a failed start.

If the stand-in keeps waiting, the driver notes why in
`portripple-hidkey-driver.log` in the temporary directory of its host account.
`install.ps1` collects it with the system logs in`n`target\hidkey-diagnostics.log`.

The driver follows the outline of Microsoft's description of WDF HID minidrivers
and of the `vhidmini2` sample, without its source.
