# A Windows Installer administrative image is isolated from installed products.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Msi, [Parameter(Mandatory)][string]$Payload)
$ErrorActionPreference='Stop'
$Msi=(Resolve-Path -LiteralPath $Msi).Path
$Payload=(Resolve-Path -LiteralPath $Payload).Path
$expected=@(
    'Ember Stage\Ember Stage.exe','Ember Stage\Ember Library.exe','VST3\Ember Stage.vst3',
    'Ember Stage\GettingStarted.txt','Ember Stage\JUCE-LICENSE.md','Ember Stage\drawbar-LICENSE.txt',
    'Ember Stage\LICENSE','Ember Stage\THIRD_PARTY.md','Ember Stage\VST3-SDK-LICENSE.txt','Ember Stage\SOURCE-CODE.txt'
)
$checksum=(Get-Content -LiteralPath "$Msi.sha256" -Raw).Trim()
if ($checksum -ne ((Get-FileHash -LiteralPath $Msi).Hash+'  '+[IO.Path]::GetFileName($Msi))) {
    throw 'Invalid MSI checksum'
}
$base=Split-Path $Payload
$name='Extract-'+[guid]::NewGuid().ToString('N')
$folder=Join-Path $base $name
$log=Join-Path $base 'verify-msi.log'
try {
    $arguments=@('/a',('"'+$Msi+'"'),'/qn','/norestart',('TARGETDIR="'+$folder+'"'),'/L*v',('"'+$log+'"'))
    $p=Start-Process -FilePath msiexec.exe -ArgumentList $arguments -WindowStyle Hidden -Wait -PassThru
    if ($p.ExitCode) {throw "MSI extraction failed ($($p.ExitCode)). See $log"}
    $actual=Get-ChildItem -LiteralPath $folder -Force -File -Recurse |
        ForEach-Object {[IO.Path]::GetRelativePath($folder,$_.FullName)}
    if (Compare-Object ($expected + [IO.Path]::GetFileName($Msi)) $actual) {
        throw "Unexpected files in MSI administrative image: $actual"
    }
    foreach ($file in $expected) {
        $extracted=Get-FileHash -LiteralPath (Join-Path $folder $file)
        $source=Get-FileHash -LiteralPath (Join-Path $Payload ([IO.Path]::GetFileName($file)))
        if ($source.Hash -ne $extracted.Hash) {throw "Payload mismatch: $file"}
    }
    Write-Host "PASS Windows Installer extraction, manifest and SHA-256 for MSI and $($expected.Count) files"
} finally {
    if (Test-Path -LiteralPath $folder) {
        $path=(Resolve-Path -LiteralPath $folder).Path
        if ((Split-Path $path) -ne $base -or (Split-Path $path -Leaf) -ne $name) {
            throw "Unexpected extraction directory: $path"
        }
        Remove-Item -LiteralPath $path -Recurse -Force
    }
}
