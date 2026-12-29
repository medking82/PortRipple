# Builds the driver package with the WDK from NuGet, kept in target\hidkey-kit:
# nothing is installed on the computer. `sign.ps1` signs what this leaves.
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path "$PSScriptRoot\..\..\..").Path
$kit = "$repo\target\hidkey-kit"
$root = "$kit\root"
$cargo = "$HOME\.cargo\bin\cargo.exe"

if (-not (Test-Path "$root\Include")) {
    throw "No kit in $root. See README.md beside this script."
}
$version = (Get-ChildItem "$root\Include" -Directory -Filter '10.*' | Sort-Object Name | Select-Object -Last 1).Name
$env:WDKContentRoot = $root
$env:Version_Number = $version
$env:LIBCLANG_PATH = Split-Path (Get-ChildItem "$kit\libclang.runtime.win-x64" -Recurse -Filter libclang.dll).FullName
# wdk-build takes the Cargo.lock above the target directory for the driver's, so
# the default directory beside the driver stays.
$env:CARGO_TARGET_DIR = "$PSScriptRoot\driver\target"

Push-Location "$PSScriptRoot\driver"
try {
    & $cargo build --release
    if ($LASTEXITCODE) { throw 'cargo build failed' }
} finally {
    Pop-Location
}

$package = "$repo\target\hidkey-package"
if (Test-Path $package) { Remove-Item $package -Recurse -Force }
New-Item -ItemType Directory $package | Out-Null
Copy-Item "$env:CARGO_TARGET_DIR\release\portripple_hidkey.dll" $package
# wdk-build links every driver with /INTEGRITYCHECK, and Windows then refuses a
# DLL that this computer's certificate signed. The linker does not take it back
# (LNK4056), so editbin clears the flag, before the catalog and the signature.
$tools = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -find 'VC\Tools\MSVC\**\bin\Hostx64\x64\editbin.exe' | Select-Object -Last 1
& $tools /nologo /INTEGRITYCHECK:NO "$package\portripple_hidkey.dll"
if ($LASTEXITCODE) { throw 'editbin failed' }
if (& (Join-Path (Split-Path $tools) 'dumpbin.exe') /headers "$package\portripple_hidkey.dll" | Select-String 'Check integrity') {
    throw 'The DLL still asks for forced integrity checking.'
}
Copy-Item "$PSScriptRoot\driver\portripple_hidkey.inx" "$package\portripple_hidkey.inf"

$bin = "$root\bin\$version"
& "$bin\x64\stampinf.exe" -f "$package\portripple_hidkey.inf" -d '*' -a amd64 -v '*' -u 2.33.0
if ($LASTEXITCODE) { throw 'stampinf failed' }
& "$root\tools\$version\x64\infverif.exe" /w /v "$package\portripple_hidkey.inf"
if ($LASTEXITCODE) { throw 'infverif failed' }
& "$bin\x86\Inf2Cat.exe" /driver:$package /os:10_X64 /uselocaltime
if ($LASTEXITCODE) { throw 'Inf2Cat failed' }
Get-ChildItem $package | ForEach-Object { "$($_.Name) $($_.Length)" }
