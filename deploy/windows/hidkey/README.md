# Virtual security key for Windows (experiment)

A UMDF 2 driver, written in Rust, that shows Windows a FIDO HID device
(usage page `0xF1D0`, usage 1, 64-byte reports). It moves the reports over the
pipe `\\.\pipe\portripple-hidkey`. `portripple hidkey SSH_ALIAS` passes them to the
security key of a paired computer and connects again when that session ends;
`portripple hidkey-stub` answers `CTAPHID_INIT` and `authenticatorGetInfo`
itself, for tests without a key.

With the driver installed, Connect on a paired security key in the app does the
same, and Disconnect frees it. After one refused PIN request the connection
ends: a key erases itself after eight wrong PINs.

The computer with the key passes on no request for large blobs, so Windows does
not hear that the key has them.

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
portripple hidkey SSH_ALIAS            # as yourself
.\deploy\windows\hidkey\uninstall.ps1  # as administrator
```

`build.ps1` clears the DLL's forced integrity checking flag. With it,
Windows 11 build 26300 installed the package but refused to load the DLL in
`WUDFHost.exe` (event 3004, invalid root certificate).

If the stand-in keeps waiting, the driver notes why in
`portripple-hidkey-driver.log` in the temporary directory of its host account.
`install.ps1` collects it with the system logs in
`target\hidkey-diagnostics.log`.

The driver follows the outline of Microsoft's description of WDF HID minidrivers
and of the `vhidmini2` sample, without its source.
