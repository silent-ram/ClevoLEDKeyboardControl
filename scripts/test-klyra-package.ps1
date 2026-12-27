[CmdletBinding()]
param([Parameter(Mandatory)][string]$Directory)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath $Directory).Path
$setup=Join-Path $root 'KlyraSetup.exe'
$version=(Get-Item -LiteralPath $setup).VersionInfo.ProductVersion
if (!$version -or (Get-Item -LiteralPath $setup).VersionInfo.ProductName -ne 'Klyra') {throw 'Unexpected product information'}
$identity=(Get-Item -LiteralPath $setup).VersionInfo
if ($identity.FileDescription -cne 'Klyra' -or $identity.InternalName -cne 'Klyra' -or $identity.OriginalFilename -cne 'Klyra.exe') {throw 'Stale Windows executable identity'}
if (Test-Path -LiteralPath (Join-Path $root 'clevo-rgb.exe')) {throw 'Obsolete binary in current release'}
$expected=(Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash
$side=Get-Content -LiteralPath "$setup.sha256" -Encoding ascii
if ($side.Count -ne 2 -or $side[0] -cne ($expected.ToLowerInvariant()+'  KlyraSetup.exe') -or $side[1] -cne ('# bytes='+(Get-Item -LiteralPath $setup).Length)) {throw 'Installer sidecar mismatch'}
$legacy='ClevoLEDKeyboardControlSetup.exe'
if ($version.Contains('-preview.') -eq (Test-Path -LiteralPath (Join-Path $root $legacy))) {throw 'Classic download alias belongs to stable builds only'}
$hashes=@{}
foreach ($line in Get-Content -LiteralPath (Join-Path $root 'SHA256SUMS.txt') -Encoding UTF8) {
    if ($line -cnotmatch '^([a-f0-9]{64})  ([^\\:]+)$') {throw 'Malformed checksum manifest'}
    $hash=$Matches[1]
    $name=$Matches[2]
    if ($name.StartsWith('/') -or $name.Split('/') -contains '..' -or $hashes.ContainsKey($name) -or $name -like '*.dll') {throw "Unexpected path  $name"}
    $hashes[$name]=$hash
    if ((Get-FileHash -LiteralPath (Join-Path $root $name)).Hash -ne $hash) {throw "Checksum mismatch  $name"}
    if ($name -like '*.exe' -and $hash -ne $expected) {throw "Unexpected executable  $name"}
}
foreach ($name in 'KlyraSetup.exe','KlyraSetup.exe.sha256','KlyraPreview.exe','Klyra.exe','LICENSE','NOTICE','THIRD-PARTY-NOTICES.txt','逐帧回放/frames.csv') {
    if (!$hashes.ContainsKey($name)) {throw "Missing required file  $name"}
}
if (!$version.Contains('-preview.') -and $hashes[$legacy] -ne $expected) {throw 'Classic updater alias does not match KlyraSetup.exe'}
$hashes['SHA256SUMS.txt']=(Get-FileHash -LiteralPath (Join-Path $root 'SHA256SUMS.txt')).Hash
$archive="$root.zip"
$zip=[IO.Compression.ZipFile]::OpenRead($archive)
try {
    $seen=@{}
    foreach ($entry in $zip.Entries) {
        if (!$entry.Name) {continue}
        $name=$entry.FullName.Replace('\','/').Split('/',2)[1]
        if (!$hashes.ContainsKey($name) -or $seen.ContainsKey($name)) {throw "Unexpected ZIP entry  $name"}
        $stream=$entry.Open()
        try {
            $sha=[Security.Cryptography.SHA256]::Create()
            try {$hash=[BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-','')}finally{$sha.Dispose()}
        } finally {$stream.Dispose()}
        if ($hash -ne $hashes[$name]) {throw "ZIP mismatch  $name"}
        $seen[$name]=$true
    }
    if ($seen.Count -ne $hashes.Count) {throw 'Incomplete ZIP archive'}
} finally {$zip.Dispose()}
"Verified Klyra $version   $($hashes.Count) files   installer SHA-256 $expected"
