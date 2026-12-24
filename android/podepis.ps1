<#
Stáhne poslední sestavenou aplikaci z GitHubu a podepíše ji vaším klíčem pro Google Play.
Při prvním spuštění klíč vytvoří. Heslo zadáváte jen vy, nikam se neukládá.
#>
param(
    [string]$Klic = (Join-Path $HOME '.jarvis-podpis\nahravaci-klic.jks'),
    [string]$Kam = (Join-Path $HOME 'Downloads\jarvis.aab')
)
$ErrorActionPreference = 'Stop'

$jdk = @($env:JAVA_HOME) + @(Get-ChildItem 'C:\Program Files\Microsoft', 'C:\Program Files\Java', 'C:\Program Files\Eclipse Adoptium' -Directory -Filter 'jdk*' -ErrorAction SilentlyContinue | ForEach-Object FullName) |
    Where-Object { $_ -and (Test-Path (Join-Path $_ 'bin\jarsigner.exe')) } | Select-Object -Last 1
if (-not $jdk) { throw 'Chybí Java JDK (jarsigner.exe).' }

Push-Location $PSScriptRoot
try {
    $beh = gh run list --workflow android.yml --branch main --status success --limit 1 --json databaseId --jq '.[0].databaseId'
    if ($LASTEXITCODE -or -not $beh) { throw 'Na GitHubu není hotové sestavení aplikace.' }
    $docasna = Join-Path ([IO.Path]::GetTempPath()) "jarvis-aab-$beh-$PID"
    gh run download $beh --name jarvis-aab --dir $docasna
    if ($LASTEXITCODE) { throw 'Aplikaci se nepodařilo stáhnout.' }
} finally { Pop-Location }

try {
    if (-not (Test-Path $Klic)) {
        New-Item -ItemType Directory -Force (Split-Path $Klic) | Out-Null
        Write-Host "Vytvářím nový podpisový klíč: $Klic"
        Write-Host 'Vymyslete k němu heslo a obojí si zazálohujte.'
        & "$jdk\bin\keytool.exe" -genkeypair -keystore $Klic -alias jarvis -keyalg RSA -keysize 4096 -validity 10000 -dname 'CN=Jarvis'
        if ($LASTEXITCODE) { throw 'Klíč se nepodařilo vytvořit.' }
    }
    $aab = Join-Path $docasna 'app-release.aab'
    Write-Host 'Podepisuji, zadejte heslo ke klíči.'
    & "$jdk\bin\jarsigner.exe" -keystore $Klic -sigalg SHA256withRSA -digestalg SHA-256 $aab jarvis
    if ($LASTEXITCODE) { throw 'Podpis se nepovedl.' }
    Copy-Item $aab $Kam -Force
    Write-Host "Hotovo. Do Google Play nahrajte: $Kam"
} finally {
    Remove-Item $docasna -Recurse -Force
}
