# Update the single-file Windows VST3 without changing the user's chosen library.
[CmdletBinding(SupportsShouldProcess)]
param([string]$Directory = "$env:CommonProgramFiles\VST3")
$ErrorActionPreference = 'Stop'
$name = 'Ember Stage.vst3'
$source = (Resolve-Path -LiteralPath (Join-Path (Split-Path $PSScriptRoot) "Release\$name")).Path
$target = [IO.Path]::GetFullPath((Join-Path $Directory $name))
if ([IO.Directory]::Exists($target)) { throw "A VST3 bundle already exists at $target" }
$hash = (Get-FileHash -LiteralPath $source).Hash
if ([IO.File]::Exists($target) -and (Get-FileHash -LiteralPath $target).Hash -eq $hash) {
    Write-Output "Already installed: $target"
    return
}
if (!$PSCmdlet.ShouldProcess($target, 'Install Ember Stage VST3')) { return }
[IO.Directory]::CreateDirectory($Directory) | Out-Null
$temp = "$target.$([guid]::NewGuid()).tmp"
try {
    [IO.File]::Copy($source, $temp)
    if ((Get-FileHash -LiteralPath $temp).Hash -ne $hash) { throw 'Staged plugin checksum mismatch' }
    if ([IO.File]::Exists($target)) {
        $old = (Get-FileHash -LiteralPath $target).Hash
        $backup = Join-Path $env:LOCALAPPDATA "Ember Stage\Backups\$old"
        [IO.Directory]::CreateDirectory($backup) | Out-Null
        $copy = Join-Path $backup "$name.bak"
        if (![IO.File]::Exists($copy)) { [IO.File]::Copy($target, $copy) }
        if ((Get-FileHash -LiteralPath $copy).Hash -ne $old) { throw 'Backup checksum mismatch' }
        Write-Output "Backup: $copy"
        [IO.File]::Replace($temp, $target, [NullString]::Value)
    } else {
        [IO.File]::Move($temp, $target)
    }
    Write-Output "Installed: $target"
} finally {
    if ([IO.File]::Exists($temp)) { [IO.File]::Delete($temp) }
}
