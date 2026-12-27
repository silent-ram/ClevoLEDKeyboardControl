[CmdletBinding()]
param(
    [Parameter(Mandatory, Position=0)]
    [ValidatePattern('^[1-9]\d*\.(0|[1-9]\d*)\.(0|[1-9]\d*)(-preview\.[1-9]\d*)?$')]
    [string]$Version
)
$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
$manifest=Join-Path $root 'native/windows/Cargo.toml'
$lock=Join-Path $root 'native/windows/Cargo.lock'
$core=($Version -split '-')[0]
if ([version]$core -lt [version]'4.0.0') { throw 'Klyra releases start at 4.0.0.' }
foreach ($number in ($Version -split '\.|-preview\.')) {
    if ([uint32]$number -gt 65535) { throw 'Each Windows version field must be in the range 0..65535.' }
}
if ($Version.Length -gt 32) { throw 'Version is too long for the original statistics API.' }
$manifestText=[IO.File]::ReadAllText($manifest)
$lockText=[IO.File]::ReadAllText($lock)
$match=[regex]::Match($manifestText,'(?m)^version = "([^"]+)"')
if (!$match.Success) { throw 'Package version not found.' }
$old=$match.Groups[1].Value
$pattern='(?m)(^name = "clevo-rgb"\r?\nversion = ")'+[regex]::Escape($old)+'"'
if ([regex]::Matches($lockText,$pattern).Count -ne 1) { throw 'Resolve lockfile mismatch before setting a release version.' }
$updated=$manifestText.Replace(('version = "'+$old+'"'),('version = "'+$Version+'"'))
$newLock=[regex]::Replace($lockText,$pattern,([System.Text.RegularExpressions.MatchEvaluator]{param($m) $m.Groups[1].Value+$Version+'"'}))
if ($old -ne $Version) {
    $encoding=[Text.UTF8Encoding]::new($false)
    try {
        [IO.File]::WriteAllText($manifest,$updated,$encoding)
        [IO.File]::WriteAllText($lock,$newLock,$encoding)
    } catch {
        [IO.File]::WriteAllText($manifest,$manifestText,$encoding)
        [IO.File]::WriteAllText($lock,$lockText,$encoding)
        throw
    }
}
"Desktop package version  $Version"
