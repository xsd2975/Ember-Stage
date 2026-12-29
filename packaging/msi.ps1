# Build a single self-contained, per-machine MSI using Windows Installer and makecab.
param([Parameter(Mandatory)][string]$Payload,[Parameter(Mandatory)][string]$Dist,
      [Parameter(Mandatory)][string]$Version,[Parameter(Mandatory)][string]$Product,
      [Parameter(Mandatory)][string]$Upgrade)
$ErrorActionPreference='Stop'
$base="Ember-Stage-$version-win-x64"
$files=@(
    @('Player','Ember Stage.exe','EMBER.EXE','APP','{41E55737-324A-4157-A73C-C813F2BBD501}'),
    @('Library','Ember Library.exe','LIBRARY.EXE','APP','{CE7D9A1D-7A16-4805-B822-A6A7647467D6}'),
    @('Plugin','Ember Stage.vst3','EMBER.VST','VST','{F6258E15-D4EB-4F5D-B526-25DEE6E70FFA}'),
    @('Guide','GettingStarted.txt','START.TXT','APP','{97BF3E56-C35C-4B96-A188-7E6B112603D9}'),
    @('Drawbar','drawbar-LICENSE.txt','DRAWBAR.TXT','APP','{B6B495D9-63D4-4460-A838-68061409D928}'),
    @('Juce','JUCE-LICENSE.md','JUCE.MD','APP','{77512015-5E1A-4B6B-A94F-E2F514B1D35E}'),
    @('Vst3','VST3-SDK-LICENSE.txt','VST3.TXT','APP','{7AE27F59-C61B-4DB2-9B73-35C8A027032B}'),
    @('ProjectLicense','LICENSE','LICENSE.TXT','APP','{7E2B17A2-3B07-4DA5-9A0A-5B142DEEF35D}'),
    @('ThirdParty','THIRD_PARTY.md','THIRD.TXT','APP','{4A8AE0AF-4F2D-45BA-9175-1AC8B55A7EE1}'),
    @('Source','SOURCE-CODE.txt','SOURCE.TXT','APP','{9F215E1D-A8F6-4E9D-9C0F-33F10EBA1AE7}')
)
# Always pass an explicit allowlist. The developer's Release directory may contain user paths.
$ddf=@('.OPTION EXPLICIT','.Set CabinetNameTemplate=Ember.cab','.Set DiskDirectoryTemplate=.','.Set Cabinet=on',
       '.Set Compress=on','.Set CompressionType=MSZIP','.Set MaxDiskSize=0','.Set MaxCabinetSize=0')
foreach($file in $files) {
    $ddf+='"'+$file[1]+'" '+$file[0]
}
$msi=Join-Path $Payload ('Ember-'+[guid]::NewGuid()+'.msi')
Push-Location $Payload
try {
    $ddf | Set-Content files.ddf -Encoding ascii
    makecab.exe /V1 /F files.ddf | Out-Null
    if ($LASTEXITCODE) {throw 'Cannot compress files'}
    $wi=New-Object -ComObject WindowsInstaller.Installer
    function Invoke-InstallerMember($object,$name,$arguments=@(),$binding='InvokeMethod') {
        $raw=[object[]]::new($arguments.Count)
        for($n=0;$n -lt $arguments.Count;++$n){$raw[$n]=$arguments[$n].PSObject.BaseObject}
        $object.GetType().InvokeMember($name,$binding,$null,$object,$raw)
    }
    $db=Invoke-InstallerMember $wi OpenDatabase @($msi,3)
    function Invoke-MsiSql([string]$sql,$record=$null) {
        try {
            $view=Invoke-InstallerMember $db OpenView @($sql)
            if($null -eq $record){ Invoke-InstallerMember $view Execute }
            else {Invoke-InstallerMember $view Execute @($record)}
            Invoke-InstallerMember $view Close
        } catch { throw "$sql   $_" }
    }
    function Add-InstallerTable([string]$name,[string]$schema,[string]$keys) {
        $fields=foreach($part in $schema.Split(',')){
            $col,$type=$part.Trim().Split(' ',2)
            '`'+$col+'` '+$type
        }
        $primary=($keys.Split(',') | ForEach-Object {'`'+$_+'`'}) -join ','
        Invoke-MsiSql ('CREATE TABLE `'+$name+'` ('+($fields -join ',')+' PRIMARY KEY '+$primary+')')
    }
    function Add-InstallerRow([string]$table,[string]$columns,[object[]]$values) {
        $cols=($columns.Split(',')|ForEach-Object {'`'+$_+'`'}) -join ','
        $vals=($values|ForEach-Object {if($_ -is [int]){"$_"}else{"'$_'"}}) -join ','
        Invoke-MsiSql ('INSERT INTO `'+$table+'` ('+$cols+') VALUES ('+$vals+')')
    }
    $summary=Invoke-InstallerMember $db SummaryInformation @(15) GetProperty
    $properties=@{1=1252;2='Installation Database';3='Ember Stage';4='Redwood Audio';7='x64;1033';
                  9=([guid]::NewGuid().ToString('B').ToUpperInvariant());14=500;15=2;18='Ember Stage';19=2}
    foreach($pair in $properties.GetEnumerator()){
        Invoke-InstallerMember $summary Property @($pair.Key,$pair.Value) SetProperty
    }
    Invoke-InstallerMember $summary Persist
    Add-InstallerTable Property 'Property CHAR(72) NOT NULL,Value CHAR(0) NOT NULL LOCALIZABLE' Property
    $props=@{ProductName='Ember Stage'; ProductVersion=$version; ProductLanguage='1033'; ALLUSERS='1';
             Manufacturer='Redwood Audio'; ProductCode=$product; UpgradeCode=$upgrade; ARPNOMODIFY='1';
             SecureCustomProperties='PREVIOUSVERSIONS;NEWERVERSIONS'; REINSTALLMODE='amus'}
    foreach($p in $props.GetEnumerator()){Add-InstallerRow Property 'Property,Value' @($p.Key,$p.Value)}
    Add-InstallerTable Directory 'Directory CHAR(72) NOT NULL,Directory_Parent CHAR(72),DefaultDir CHAR(255) NOT NULL LOCALIZABLE' Directory
    Add-InstallerRow Directory 'Directory,DefaultDir' @('TARGETDIR','SourceDir')
    foreach($d in @(@('ProgramFiles64Folder','TARGETDIR','.'),@('APP','ProgramFiles64Folder','EMBER|Ember Stage'),
                    @('CommonFiles64Folder','TARGETDIR','.'),@('VST','CommonFiles64Folder','VST3'),
                    @('ProgramMenuFolder','TARGETDIR','.'),@('MENU','ProgramMenuFolder','EMBER|Ember Stage'))) {
        Add-InstallerRow Directory 'Directory,Directory_Parent,DefaultDir' $d
    }
    Add-InstallerTable Feature 'Feature CHAR(38) NOT NULL,Feature_Parent CHAR(38),Title CHAR(64) LOCALIZABLE,Description CHAR(255) LOCALIZABLE,Display SHORT,Level SHORT NOT NULL,Directory_ CHAR(72),Attributes SHORT NOT NULL' Feature
    Add-InstallerRow Feature 'Feature,Title,Display,Level,Directory_,Attributes' @('Main','Ember Stage',1,1,'APP',0)
    Add-InstallerRow Feature 'Feature,Title,Display,Level,Directory_,Attributes' @('Standalone','Standalone',2,2,'APP',0)
    Add-InstallerRow Feature 'Feature,Title,Display,Level,Directory_,Attributes' @('VST3','VST3',3,2,'VST',0)
    Add-InstallerTable Component 'Component CHAR(72) NOT NULL,ComponentId CHAR(38),Directory_ CHAR(72) NOT NULL,Attributes SHORT NOT NULL,Condition CHAR(255),KeyPath CHAR(72)' Component
    Add-InstallerTable FeatureComponents 'Feature_ CHAR(38) NOT NULL,Component_ CHAR(72) NOT NULL' 'Feature_,Component_'
    Add-InstallerTable File 'File CHAR(72) NOT NULL,Component_ CHAR(72) NOT NULL,FileName CHAR(255) NOT NULL LOCALIZABLE,FileSize LONG NOT NULL,Version CHAR(72),Language CHAR(20),Attributes SHORT,Sequence SHORT NOT NULL' File
    $position=0
    foreach($f in $files) {
        $id=$f[0]; $name=$f[1]; $position++
        Add-InstallerRow Component 'Component,ComponentId,Directory_,Attributes,KeyPath' @($id,$f[4],$f[3],256,$id)
        $feature=switch($id){'Player' {'Standalone'} 'Plugin' {'VST3'} default {'Main'}}
        Add-InstallerRow FeatureComponents 'Feature_,Component_' @($feature,$id)
        $cols='File,Component_,FileName,FileSize,Attributes,Sequence'
        $v=@($id,$id,($f[2]+'|'+$name),[int](Get-Item -LiteralPath $name).Length,512,$position)
        $info=[Diagnostics.FileVersionInfo]::GetVersionInfo((Resolve-Path -LiteralPath $name).Path)
        if($info.FileVersion) {
            $cols+=',Version'
            $v+=(@($info.FileMajorPart,$info.FileMinorPart,$info.FileBuildPart,$info.FilePrivatePart) -join '.')
        }
        Add-InstallerRow File $cols $v
    }
    Add-InstallerTable Shortcut 'Shortcut CHAR(72) NOT NULL,Directory_ CHAR(72) NOT NULL,Name CHAR(128) NOT NULL LOCALIZABLE,Component_ CHAR(72) NOT NULL,Target CHAR(72) NOT NULL,Arguments CHAR(255),Description CHAR(255) LOCALIZABLE,Hotkey SHORT,Icon_ CHAR(72),IconIndex SHORT,ShowCmd SHORT,WkDir CHAR(72)' Shortcut
    foreach($s in @(@('Player','EMBER|Ember Stage'),@('Library','LIBRARY|Ember Library'),@('Guide','START|Getting Started'))) {
        Add-InstallerRow Shortcut 'Shortcut,Directory_,Name,Component_,Target,WkDir' @($s[0],'MENU',$s[1],$s[0],('[#'+$s[0]+']'),'APP')
    }
    Add-InstallerTable RemoveFile 'FileKey CHAR(72) NOT NULL,Component_ CHAR(72) NOT NULL,FileName CHAR(255) LOCALIZABLE,DirProperty CHAR(72) NOT NULL,InstallMode SHORT NOT NULL' FileKey
    Add-InstallerRow RemoveFile 'FileKey,Component_,DirProperty,InstallMode' @('MenuFolder','Library','MENU',2)
    Add-InstallerTable Media 'DiskId SHORT NOT NULL,LastSequence SHORT NOT NULL,DiskPrompt CHAR(64) LOCALIZABLE,Cabinet CHAR(255),VolumeLabel CHAR(32),Source CHAR(72)' DiskId
    Add-InstallerRow Media 'DiskId,LastSequence,Cabinet' @(1,$position,'#Ember.cab')
    $rec=Invoke-InstallerMember $wi CreateRecord @(2)
    Invoke-InstallerMember $rec StringData @(1,'Ember.cab') SetProperty
    Invoke-InstallerMember $rec SetStream @(2,"$Payload\Ember.cab")
    Invoke-MsiSql 'INSERT INTO `_Streams` (`Name`,`Data`) VALUES (?,?)' $rec
    Add-InstallerTable Upgrade 'UpgradeCode CHAR(38) NOT NULL,VersionMin CHAR(20),VersionMax CHAR(20),Language CHAR(255),Attributes LONG NOT NULL,Remove CHAR(255),ActionProperty CHAR(72) NOT NULL' 'UpgradeCode,VersionMin,VersionMax,Language,Attributes'
    # MSI compares three numeric fields. Include equal versions (0x200)
    # to replace a beta with the next build or the final installer.
    Add-InstallerRow Upgrade 'UpgradeCode,VersionMax,Attributes,ActionProperty' @($upgrade,$version,513,'PREVIOUSVERSIONS')
    Add-InstallerRow Upgrade 'UpgradeCode,VersionMin,Attributes,ActionProperty' @($upgrade,$version,2,'NEWERVERSIONS')
    Add-InstallerTable LaunchCondition 'Condition CHAR(255) NOT NULL,Description CHAR(255) NOT NULL LOCALIZABLE' Condition
    Add-InstallerRow LaunchCondition 'Condition,Description' @('Installed OR NOT NEWERVERSIONS','A newer version is already installed.')
    Add-InstallerRow LaunchCondition 'Condition,Description' @('Installed OR (VersionNT64 AND VersionNT >= 603)','Ember Stage requires 64-bit Windows 10 or later.')
    $actions=@{FindRelatedProducts=25; LaunchConditions=100; CostInitialize=800; FileCost=900; CostFinalize=1000;
        InstallValidate=1400; InstallInitialize=1500; RemoveExistingProducts=1501; ProcessComponents=1600;
        UnpublishFeatures=1800; RemoveShortcuts=3200; RemoveFiles=3500; InstallFiles=4000; CreateShortcuts=4500;
        RegisterUser=6000; RegisterProduct=6100; PublishFeatures=6300; PublishProduct=6400; InstallFinalize=6600}
    foreach($seq in 'InstallExecuteSequence','AdminExecuteSequence') {
        Add-InstallerTable $seq 'Action CHAR(72) NOT NULL,Condition CHAR(255),Sequence SHORT' Action
        if($seq -eq 'AdminExecuteSequence') {
            $actions=@{CostInitialize=800; FileCost=900; CostFinalize=1000; InstallValidate=1400;
                       InstallInitialize=1500; InstallAdminPackage=3900; InstallFiles=4000; InstallFinalize=6600}
        }
        foreach($a in $actions.GetEnumerator()) {Add-InstallerRow $seq 'Action,Sequence' @($a.Key,$a.Value)}
    }
    Invoke-InstallerMember $db Commit
    foreach($obj in @($rec,$summary,$db,$wi)){[void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($obj)}
    [GC]::Collect()
    [GC]::WaitForPendingFinalizers()
    $out=Join-Path $Dist "$base.msi"
    Copy-Item -LiteralPath $msi -Destination $out -Force
    Remove-Item -LiteralPath $msi
    $hash=(Get-FileHash -LiteralPath $out).Hash.ToLowerInvariant()
    "$hash  $base.msi" | Set-Content "$out.sha256" -Encoding ascii
    & "$PSScriptRoot\verify.ps1" -Msi $out -Payload $Payload
    Get-Item -LiteralPath $out | Select-Object FullName,Length
} finally {Pop-Location}
