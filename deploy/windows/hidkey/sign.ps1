# Signs the package of `build.ps1` with a new certificate of this computer and
# deletes the private key. Each new build needs a new certificate, and
# `install.ps1` trusts exactly the one that is left beside the package.
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path "$PSScriptRoot\..\..\..").Path
$package = "$repo\target\hidkey-package"
$signtool = (Get-ChildItem "$repo\target\hidkey-kit\root\bin\*\x64\signtool.exe" | Select-Object -Last 1).FullName

# Code signing only and no certificate authority: whoever trusts it as a root
# trusts nothing that it could issue.
$certificate = New-SelfSignedCertificate -Type CodeSigningCert `
    -Subject "CN=PortRipple hidkey test $(Get-Date -Format 'yyyy-MM-dd HHmmss')" `
    -CertStoreLocation Cert:\CurrentUser\My -KeyExportPolicy NonExportable `
    -NotAfter (Get-Date).AddYears(1) -TextExtension '2.5.29.19={text}CA=false'
try {
    & $signtool sign /fd SHA256 /sha1 $certificate.Thumbprint "$package\portripple_hidkey.dll" "$package\portripple_hidkey.cat"
    if ($LASTEXITCODE) { throw 'signtool failed' }
    Export-Certificate -Cert $certificate -FilePath "$package\hidkey-test.cer" | Out-Null
} finally {
    Remove-Item "Cert:\CurrentUser\My\$($certificate.Thumbprint)" -DeleteKey
    # New-SelfSignedCertificate also leaves a public copy here.
    Remove-Item "Cert:\CurrentUser\CA\$($certificate.Thumbprint)" -ErrorAction SilentlyContinue
}
"thumbprint $($certificate.Thumbprint)"
"private key left: $(Test-Path "Cert:\CurrentUser\My\$($certificate.Thumbprint)")"
