[CmdletBinding()]
param(
    [switch]$WithAudioDevices,
    [switch]$Draft,
    [string]$NotesFile
)
$ErrorActionPreference='Stop'
$Repository='silent-ram/Klyra'
$root=Split-Path -Parent $PSScriptRoot
$manifest=Join-Path $root 'native/windows/Cargo.toml'
$version=[regex]::Match([IO.File]::ReadAllText($manifest),'(?m)^version = "([^"]+)"').Groups[1].Value
if ($version -cnotmatch '^[1-9]\d*\.(0|[1-9]\d*)\.(0|[1-9]\d*)(-preview\.[1-9]\d*)?$' -or [version]($version -split '-')[0] -lt [version]'4.0.0') {
    throw 'Use scripts/klyra-version.ps1 first. Expected a stable or preview version, starting at 4.0.0.'
}
$pre=$version.Contains('-preview.')
$tag=if ($pre) {"rust-v$version"}else{"v$version"}
if ($Draft) {
    $target=git -C $root rev-parse HEAD
    if ($LASTEXITCODE) {throw 'Cannot resolve Git HEAD.'}
    if (git -C $root status --porcelain --untracked-files=normal) {throw 'Commit the intended source and notes before creating a draft.'}
    if (!$NotesFile) {$NotesFile=Join-Path $root "docs/releases/$version.md"}
    if (!(Test-Path -LiteralPath $NotesFile -PathType Leaf)) {throw "Missing release notes  $NotesFile"}
    $remote=gh api "repos/$Repository/commits/$target" --jq .sha
    if ($LASTEXITCODE -or $remote -ne $target) {throw 'Push the exact tested commit to the release repository first.'}
    $tags=gh api --paginate "repos/$Repository/releases?per_page=100" --jq '.[].tag_name'
    if ($LASTEXITCODE) {throw 'Could not check existing releases.'}
    if ($tag -in $tags) {throw "Release already exists  $tag"}
    $ref=git ls-remote --tags "https://github.com/$Repository.git" "refs/tags/$tag" "refs/tags/$tag^{}"
    if ($LASTEXITCODE) {throw 'Could not verify the remote tag.'}
    if ($ref -and !($ref | Where-Object { $_.StartsWith("$target" + [char]9) })) {throw 'The tag points to another commit.'}
}
$bundle=& (Join-Path $PSScriptRoot 'publish-flow.ps1') -WithAudioDevices:$WithAudioDevices -PassThru | ForEach-Object {
    if ($_.PSObject.Properties.Name -contains 'KlyraBundle') {$_}else{Write-Host $_}
}
if (!$bundle -or $bundle.Tag -ne $tag) { throw 'Packaging did not return the requested release.' }
$directory=$bundle.KlyraBundle
$binary=Join-Path $directory 'KlyraSetup.exe'
$files=@($binary,"$binary.sha256",$bundle.Archive)
if (!$pre) {$files+=(Join-Path $directory 'ClevoLEDKeyboardControlSetup.exe')}
& (Join-Path $PSScriptRoot 'test-klyra-package.ps1') -Directory $directory
if (!$Draft) {
    "Local release  $tag"
    $files
    'No remote changes. Use -Draft after reviewing and pushing the release commit.'
    return
}
if ((git -C $root rev-parse HEAD) -ne $target -or (git -C $root status --porcelain --untracked-files=normal)) { throw 'Source changed while building.' }
$flags=@('release','create',$tag,'--repo',$Repository,'--target',$target,'--title',"Klyra $version",'--draft','--notes-file',$NotesFile)
if ($pre) {$flags+='--prerelease';$flags+='--latest=false'}else{$flags+='--latest'}
& gh @flags @files
if ($LASTEXITCODE) { throw 'Draft upload failed. Inspect the draft and assets before retrying.' }
"Review the draft, its tag, the Latest flag and all assets before publishing  $tag"
