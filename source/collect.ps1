$ErrorActionPreference="Stop"
Push-Location (Split-Path $PSScriptRoot)
try {
    $stage = .\source\host.cmd --build-dir
    if ($LASTEXITCODE -ne 0 -or !$stage) { throw 'Cannot determine build directory' }
    $build = Join-Path $stage 'build'
    $art="$build/Ember_artefacts/Release"
    New-Item -ItemType Directory -Force -Path Release|Out-Null
    $exe = 'Release/Ember Stage.exe'
    if (Get-Process -Name 'Ember Stage' -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq "$PWD\Release\Ember Stage.exe" }) {
        $exe = 'Release/Ember Stage 4-7.exe'
        Write-Warning "The old standalone is running. Publishing to $exe"
    }
    Copy-Item "$art/Standalone/Ember Stage.exe" -Destination $exe -Force
    Copy-Item "$art/VST3/Ember Stage.vst3/Contents/x86_64-win/Ember Stage.vst3" Release/ -Force
    Copy-Item "$build/Release/Smoke.exe" ./Smoke.exe -Force
    if (Test-Path -LiteralPath "Release/Ember Stage.library") {
        Copy-Item -LiteralPath "Release/Ember Stage.library" -Destination "./Ember Stage.library" -Force
    }
    Copy-Item ../drawbar/LICENSE Release/drawbar-LICENSE.txt -Force
    Copy-Item src/pedal/README.md Release/Salamander-pedal-credits.md -Force

} finally { Pop-Location }
