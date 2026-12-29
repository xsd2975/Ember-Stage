# Run against the freshly packaged build without installing it or downloading content.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Work, [Parameter(Mandatory)][string]$Setup)
$ErrorActionPreference='Stop'
$Work=(Resolve-Path -LiteralPath $Work).Path
$Setup=(Resolve-Path -LiteralPath $Setup).Path
$expected=(Get-Content -LiteralPath "$Setup.sha256" -Raw).Trim()
if ($expected -ne ((Get-FileHash -LiteralPath $Setup).Hash+'  '+[IO.Path]::GetFileName($Setup))) {
    throw 'Invalid Setup checksum'
}
$scratch=New-Item -ItemType Directory -Path (Join-Path $Work ('offline-'+[guid]::NewGuid()))
$oldConfig=$env:EMBER_LIBRARY_CONFIG
Push-Location $scratch.FullName
try {
    $env:EMBER_LIBRARY_CONFIG=Join-Path $scratch.FullName 'test.library'
    New-Item -ItemType Directory -Path 'target','empty\Piano Library' | Out-Null
    (Resolve-Path 'empty').Path | Set-Content -LiteralPath $env:EMBER_LIBRARY_CONFIG -Encoding utf8NoBOM
    $smoke="$Work\host\build\Release\Smoke.exe"
    foreach ($mode in '--library','--ci') {
        & $smoke $mode
        if ($LASTEXITCODE) {throw "Smoke $mode failed with code $LASTEXITCODE"}
    }
    $csc="$env:windir\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
    & $csc /nologo /codepage:65001 /platform:x64 /target:exe /out:TestSetup.exe "$PSScriptRoot\TestSetup.cs"
    if ($LASTEXITCODE) {throw 'TestSetup compilation failed'}
    $msi=Get-ChildItem -LiteralPath "$Work\installer" -Filter '*.msi'
    if (@($msi).Count -ne 1) {throw 'Expected a single MSI in a clean build directory'}
    # A fourth argument would enable the online download test.
    .\TestSetup.exe $Setup $scratch.FullName $msi.FullName
    if ($LASTEXITCODE) {throw 'Installer UI or embedded MSI verification failed'}
} finally {
    Pop-Location
    $env:EMBER_LIBRARY_CONFIG=$oldConfig
}
