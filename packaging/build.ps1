# Run with 64-bit PowerShell 7 on Windows. No global packaging tool installation.
[CmdletBinding()]
param([string]$Work = "$env:TEMP\EmberStage-package", [switch]$ReuseBuild)
$ErrorActionPreference='Stop'
$repo=Split-Path $PSScriptRoot
$Work=[IO.Path]::GetFullPath($Work)
$oldEnv=@($env:EMBER_PACKAGE_DIR,$env:CARGO_TARGET_DIR,$env:CARGO_ENCODED_RUSTFLAGS)
Push-Location $repo
try {
    $env:EMBER_PACKAGE_DIR=Join-Path $Work 'host'
    $env:CARGO_TARGET_DIR=Join-Path $Work 'rust'
    # Keep host-specific source and registry paths out of Rust panic messages.
    # Unit separators preserve spaces in the checkout and user profile paths.
    $flags=@('-C','target-feature=+crt-static')
    foreach ($root in @($env:USERPROFILE,(Split-Path $repo),$env:CARGO_HOME) | Where-Object { $_ }) {
        $flags+="--remap-path-prefix=$root=/build"
    }
    $env:CARGO_ENCODED_RUSTFLAGS=$flags -join [char]31
    if (!$ReuseBuild) {
        .\source\dev.cmd cargo build --locked --release
        if ($LASTEXITCODE) {throw "Rust release build failed"}
        .\source\host.cmd Ember_VST3 Ember_Standalone Smoke
        if ($LASTEXITCODE) {throw "JUCE release build failed"}
    }
    $bin=Join-Path $Work 'host\build\Ember_artefacts\Release'
    $payload=(New-Item -ItemType Directory -Path "$Work\payload" -Force).FullName
    $dist=(New-Item -ItemType Directory -Path 'dist' -Force).FullName
    Copy-Item -LiteralPath "$bin\Standalone\Ember Stage.exe" -Destination $payload -Force
    Copy-Item -LiteralPath "$bin\VST3\Ember Stage.vst3\Contents\x86_64-win\Ember Stage.vst3" -Destination $payload -Force
    Copy-Item -LiteralPath '..\drawbar\LICENSE' -Destination "$payload\drawbar-LICENSE.txt" -Force
    $juce=.\source\host.cmd --juce-dir
    if ($LASTEXITCODE) {throw "Cannot find JUCE"}
    Copy-Item -LiteralPath "$juce\LICENSE.md" -Destination "$payload\JUCE-LICENSE.md" -Force
    Copy-Item -LiteralPath "$repo\LICENSE" -Destination "$payload\LICENSE" -Force
    Copy-Item -LiteralPath "$repo\THIRD_PARTY.md" -Destination "$payload\THIRD_PARTY.md" -Force
    Copy-Item -LiteralPath "$repo\packaging\VST3-SDK-LICENSE.txt" -Destination "$payload\VST3-SDK-LICENSE.txt" -Force
    Copy-Item -LiteralPath "$repo\packaging\SOURCE-CODE.txt" -Destination "$payload\SOURCE-CODE.txt" -Force
    Copy-Item -LiteralPath "$PSScriptRoot\GettingStarted.txt" -Destination $payload -Force
    $csc="$env:windir\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
    & $csc /nologo /codepage:65001 /platform:x64 /optimize+ /target:winexe "/out:$payload\Ember Library.exe" /r:System.IO.Compression.dll /r:System.IO.Compression.FileSystem.dll /resource:packaging\Catalog.tsv,Catalog.tsv packaging\Library.cs packaging\LibraryForm.cs
    if ($LASTEXITCODE) {throw "Library build failed"}
    $inner=(New-Item -ItemType Directory -Path "$Work\installer" -Force).FullName
    $package=& "$PSScriptRoot\msi.ps1" -Payload $payload -Dist $inner
    $msi=$package.FullName
    $setup=Join-Path $dist (([IO.Path]::GetFileNameWithoutExtension($msi))+'-Setup.exe')
    $digest=(Get-FileHash -LiteralPath $msi).Hash.ToLowerInvariant()
    $digest | Set-Content "$inner\sha256.txt" -Encoding ascii -NoNewline
    & $csc /nologo /codepage:65001 /platform:x64 /optimize+ /target:winexe "/out:$setup" /r:System.IO.Compression.dll /r:System.IO.Compression.FileSystem.dll /resource:packaging\Catalog.tsv,Catalog.tsv "/resource:$msi,Stage.msi" "/resource:$inner\sha256.txt,sha256.txt" packaging\Library.cs packaging\Setup.cs
    if ($LASTEXITCODE) {throw "Setup build failed"}
    $name=[IO.Path]::GetFileName($setup)
    "$((Get-FileHash -LiteralPath $setup).Hash.ToLowerInvariant())  $name" | Set-Content "$setup.sha256" -Encoding ascii
    Get-Item -LiteralPath $setup | Select-Object FullName,Length
} finally {
    $env:EMBER_PACKAGE_DIR,$env:CARGO_TARGET_DIR,$env:CARGO_ENCODED_RUSTFLAGS=$oldEnv
    Pop-Location
}
