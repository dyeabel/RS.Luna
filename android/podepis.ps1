<#
Sestaví aplikaci v tomto počítači a podepíše ji vaším klíčem pro Google Play.
Při prvním spuštění klíč vytvoří. Heslo zadáte jednou, Windows ho uloží zašifrované vedle
klíče. Přečte ho jen váš účet na tomto počítači, do repozitáře se nedostane.
#>
param(
    [string]$Klic = (Join-Path $HOME '.jarvis-podpis\nahravaci-klic.jks'),
    [string]$Kam = (Join-Path $HOME 'Downloads\jarvis.aab'),
    # Jinak ANDROID_HOME nebo řádek sdk.dir v souboru android\local.properties.
    [string]$Sdk = $env:ANDROID_HOME,
    [string]$Sestaveni = (Join-Path ([IO.Path]::GetTempPath()) 'jarvis-android'),
    # Smaže uložené heslo a zeptá se na něj znovu.
    [switch]$NoveHeslo,
    # Jen zkoušky, kontrola a sestavení bez podpisu.
    [switch]$BezPodpisu
)
$ErrorActionPreference = 'Stop'

$jdk = @($env:JAVA_HOME) + @(Get-ChildItem 'C:\Program Files\Microsoft', 'C:\Program Files\Java', 'C:\Program Files\Eclipse Adoptium' -Directory -Filter 'jdk*' -ErrorAction SilentlyContinue | ForEach-Object FullName) |
    Where-Object { $_ -and (Test-Path (Join-Path $_ 'bin\jarsigner.exe')) } | Select-Object -Last 1
if (-not $jdk) { throw 'Chybí Java JDK (jarsigner.exe).' }

$gradle = (Get-Command gradle -ErrorAction SilentlyContinue).Source
if (-not $gradle) {
    $gradle = Get-ChildItem (Join-Path $HOME '.gradle\wrapper\dists\gradle-9*\*\gradle-*\bin\gradle.bat') -ErrorAction SilentlyContinue |
        Select-Object -Last 1 -ExpandProperty FullName
}
if (-not $gradle) { throw 'Chybí Gradle 9.' }
$mistni = Join-Path $PSScriptRoot 'local.properties'
if (-not $Sdk -and (Test-Path $mistni)) {
    $radek = Get-Content $mistni | Where-Object { $_ -match '^sdk\.dir=' } | Select-Object -First 1
    $Sdk = $radek -replace '^sdk\.dir=' -replace '\\(.)', '$1'
}
if (-not $Sdk) { throw 'Kde je Android SDK? Zadejte -Sdk, ANDROID_HOME nebo sdk.dir v android\local.properties.' }
if (-not (Test-Path (Join-Path $Sdk 'platforms\android-37*'))) { throw "V $Sdk chybí Android SDK (platforms;android-37.0)." }

$env:JAVA_HOME = $jdk
$env:ANDROID_HOME = $Sdk
$env:JARVIS_SESTAVENI = $Sestaveni
$env:JARVIS_VERZE = git -C $PSScriptRoot rev-list --count HEAD
if ($LASTEXITCODE) { throw 'Číslo verze nejde zjistit z gitu.' }
& $gradle -p $PSScriptRoot --project-cache-dir (Join-Path $Sestaveni 'gradle') --console=plain testDebugUnitTest lintDebug assembleDebug bundleRelease
if ($LASTEXITCODE) { throw 'Sestavení se nepovedlo.' }
$aab = Join-Path $Sestaveni 'app\outputs\bundle\release\app-release.aab'
if ($BezPodpisu) { Write-Host "Sestaveno: $aab"; return }

if (-not (Test-Path $Klic)) {
    New-Item -ItemType Directory -Force (Split-Path $Klic) | Out-Null
    Write-Host "Vytvářím nový podpisový klíč: $Klic"
    Write-Host 'Vymyslete k němu heslo a obojí si zazálohujte.'
    & "$jdk\bin\keytool.exe" -genkeypair -keystore $Klic -alias jarvis -keyalg RSA -keysize 4096 -validity 10000 -dname 'CN=Jarvis'
    if ($LASTEXITCODE) { throw 'Klíč se nepodařilo vytvořit.' }
}
$ulozene = "$Klic.heslo"
if ($NoveHeslo -and (Test-Path $ulozene)) { Remove-Item $ulozene }
$heslo = $null
if (Test-Path $ulozene) {
    # Heslo od jiného účtu nebo z jiného počítače přečíst nejde.
    try { $heslo = Get-Content $ulozene | ConvertTo-SecureString } catch { Write-Host 'Uložené heslo nejde přečíst.' }
}
try {
    while ($true) {
        $nove = -not $heslo
        if ($nove) { $heslo = Read-Host 'Heslo ke klíči (příště už se ptát nebudu)' -AsSecureString }
        # Přes proměnnou prostředí, v příkazové řádce by heslo viděly ostatní programy.
        $env:JARVIS_HESLO = [Net.NetworkCredential]::new('', $heslo).Password
        & "$jdk\bin\keytool.exe" -list -keystore $Klic -alias jarvis -storepass:env JARVIS_HESLO *> $null
        if (-not $LASTEXITCODE) { break }
        Write-Host 'Heslo ke klíči nesedí.'
        $heslo = $null
    }
    if ($nove) { $heslo | ConvertFrom-SecureString | Set-Content $ulozene }
    Write-Host 'Podepisuji.'
    & "$jdk\bin\jarsigner.exe" -keystore $Klic -storepass:env JARVIS_HESLO -sigalg SHA256withRSA -digestalg SHA-256 $aab jarvis
    if ($LASTEXITCODE) { throw 'Podpis se nepovedl.' }
} finally {
    Remove-Item Env:JARVIS_HESLO -ErrorAction SilentlyContinue
}
Copy-Item $aab $Kam -Force
Write-Host "Hotovo. Do Google Play nahrajte: $Kam"
