# Sestaví instalační soubor Luna-instalace.exe. Je to sama Luna, na cizím počítači nepotřebuje nic
# dalšího, ani Rust nebo OpenSSL.
param([string]$Kam = "$PSScriptRoot\..\target\Luna-instalace.exe")
$ErrorActionPreference = 'Stop'
Push-Location "$PSScriptRoot\.."
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw 'Sestavení se nepovedlo.' }
    $slozka = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
    New-Item -ItemType Directory -Force (Split-Path $Kam) | Out-Null
    Copy-Item "$slozka\release\luna.exe" $Kam -Force
    $soubor = Get-Item $Kam
    $soucet = (Get-FileHash $Kam -Algorithm SHA256).Hash.ToLower()
    "{0}  ({1:N0} MB)`nSHA-256 {2}" -f $soubor.FullName, ($soubor.Length / 1MB), $soucet
} finally {
    Pop-Location
}
