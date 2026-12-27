[CmdletBinding()]
param([switch]$Check)
$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
$manifest=Join-Path $root 'native/windows/Cargo.toml'
$target=Join-Path $root 'docs/klyra/THIRD-PARTY-NOTICES.txt'
$rust='x86_64-pc-windows-gnu'
$metadata=cargo metadata --format-version 1 --locked --filter-platform $rust --manifest-path $manifest
if ($LASTEXITCODE) { throw 'Could not read locked dependencies' }
$packages=($metadata | ConvertFrom-Json).packages | Where-Object { $_.source } | Sort-Object name
$licenses=[ordered]@{}
foreach ($p in $packages) {
    if ($p.license -notmatch 'MIT') { throw "Review new license in $($p.name)" }
    $files=@('LICENSE-MIT')
    if ($p.license -match 'Unicode-3.0') { $files+='LICENSE-UNICODE' }
    foreach ($name in $files) {
        $dir=Split-Path -Parent $p.manifest_path
        $file=Get-ChildItem -LiteralPath $dir -File | Where-Object { $_.Name -eq $name } | Select-Object -First 1
        if (!$file) { throw "Missing license for $($p.name)" }
        $license=[IO.File]::ReadAllText($file.FullName).Replace("`r`n","`n").TrimEnd()
        if (!$licenses.Contains($license)) { $licenses[$license]=[System.Collections.Generic.List[string]]::new() }
        $licenses[$license].Add("$($p.name) $($p.version)")
        if ($p.name -eq 'windows_x86_64_gnu') {
            $licenses[$license].Add("windows_x86_64_msvc $($p.version)")
        }
    }
}
$body=[System.Text.StringBuilder]::new()
[void]$body.AppendLine("Klyra for Windows x64")
[void]$body.AppendLine("Third-party licenses for the locked Rust dependencies")
foreach ($license in $licenses.Keys) {
    [void]$body.AppendLine()
    [void]$body.AppendLine(('=' * 68))
    foreach ($name in $licenses[$license]) { [void]$body.AppendLine($name) }
    [void]$body.AppendLine()
    [void]$body.AppendLine($license)
}
$text=$body.ToString().Replace("`r`n","`n")
if ($Check) {
    if (!(Test-Path -LiteralPath $target) -or [IO.File]::ReadAllText($target).Replace("`r`n","`n") -cne $text) { throw 'Refresh licenses with scripts/klyra-notices.ps1' }
} else {
    [IO.Directory]::CreateDirectory((Split-Path -Parent $target)) |Out-Null
    [IO.File]::WriteAllText($target,$text,[Text.UTF8Encoding]::new($false))
}
"Checked $($packages.Count) registry packages and $($licenses.Count) license texts."
