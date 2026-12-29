# Generated beta tags never count as stable releases.
param([Parameter(Mandatory)][string]$Ref, [Parameter(Mandatory)][int]$RunNumber)
$ErrorActionPreference='Stop'
$pattern='^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$'
if ($Ref.StartsWith('refs/tags/')) {
    $tag=$Ref.Substring(10)
    if ($tag -cnotmatch $pattern) {throw "Expected vMAJOR.MINOR.PATCH"}
    $version=$tag.Substring(1)
    $beta=0
} else {
    $tags=git tag --list 'v*'
    if ($LASTEXITCODE) {throw 'Could not list release tags'}
    $last=[version]'0.1.1'
    foreach ($tag in $tags) {
        if ($tag -cmatch $pattern -and [version]$tag.Substring(1) -gt $last) {
            $last=[version]$tag.Substring(1)
        }
    }
    $version='{0}.{1}.{2}' -f $last.Major,$last.Minor,($last.Build+1)
    if ($RunNumber -lt 1) {throw 'Invalid beta number'}
    $beta=$RunNumber
    $tag="v$version-beta.$beta"
}
[pscustomobject]@{ Version=$version; Beta=$beta; Tag=$tag }
