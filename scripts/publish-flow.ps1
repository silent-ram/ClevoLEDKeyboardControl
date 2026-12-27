[CmdletBinding()]
param(
    [switch]$WithAudioDevices,
    [switch]$PassThru
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$manifest = Join-Path $root 'native/windows/Cargo.toml'
$oldCargo = $env:CARGO_HOME
$oldRustup = $env:RUSTUP_HOME
$oldPath = $env:PATH
$oldShots = $env:CLEVO_FLOW_SHOTS
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss-fff'
$version=[regex]::Match([IO.File]::ReadAllText($manifest),'(?m)^version = "([^"]+)"').Groups[1].Value
$out = Join-Path $root "publish/Klyra-$version-windows-x64-$stamp"
$shots = Join-Path $root "target/flow/shots-$stamp"
$bin = Join-Path $root 'native/windows/target/release/Klyra.exe'
$report = Join-Path $out '逐帧回放'
function Invoke-FlowCargo {
    & cargo @args
    if ($LASTEXITCODE -ne 0) { throw "Cargo failed with $LASTEXITCODE" }
}
function Test-FlowBinary([string]$File) {
    $check = Start-Process -FilePath $File -ArgumentList '--check' -PassThru -Wait -WindowStyle Hidden
    if ($check.ExitCode -ne 0) { throw "Self-test failed for $File" }
    $metadata = (Get-Item -LiteralPath $File).VersionInfo
    if ($metadata.ProductVersion -ne $version -or $metadata.ProductName -ne 'Klyra') {
        throw 'Windows executable metadata missing. Install Windows SDK and the Visual C++ x64 build tools.'
    }
}
Push-Location $root
try {
    if (Test-Path -LiteralPath (Join-Path $root 'target/cargo/bin/cargo.exe')) {
        $env:CARGO_HOME = Join-Path $root 'target/cargo'
        $env:RUSTUP_HOME = Join-Path $root 'target/rustup'
        $env:PATH = "$env:CARGO_HOME\bin;$env:PATH"
    }
    $env:CLEVO_FLOW_SHOTS = $shots
    & (Join-Path $PSScriptRoot 'klyra-notices.ps1') -Check
    Invoke-FlowCargo test --locked --release --all-targets
    Invoke-FlowCargo clippy --locked --lib --example replay --test flow --test flow_audio --test studio '--' -D warnings
    Invoke-FlowCargo clippy --manifest-path $manifest --locked --all-targets '--' -D warnings
    if ($WithAudioDevices) {
        Invoke-FlowCargo test --locked --manifest-path $manifest '--' --include-ignored --nocapture
    } else {
        Invoke-FlowCargo test --locked --manifest-path $manifest
    }
    Invoke-FlowCargo build --manifest-path $manifest --target-dir (Join-Path $root 'native/windows/target') --release --locked
    Test-FlowBinary $bin
    if (Test-Path -LiteralPath $out) { throw 'The destination already exists.' }
    New-Item -ItemType Directory -Path $out | Out-Null
    $names=@('KlyraPreview.exe','KlyraSetup.exe','Klyra.exe')
    if (!$version.Contains('-preview.')) {$names+='ClevoLEDKeyboardControlSetup.exe'}
    foreach ($name in $names) {
        $file = Join-Path $out $name
        Copy-Item -LiteralPath $bin -Destination $file
        Test-FlowBinary $file
    }
    $installer = Get-Item -LiteralPath (Join-Path $out 'KlyraSetup.exe')
    $hash = (Get-FileHash -LiteralPath $installer.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    @("$hash  KlyraSetup.exe", "# bytes=$($installer.Length)") | Set-Content -LiteralPath (Join-Path $out 'KlyraSetup.exe.sha256') -Encoding ascii
    Invoke-FlowCargo run --locked --release --example replay '--' study $report --studio
    foreach ($name in 'index.html','summary.txt','blocks.csv','frames.csv') {
        if ((Get-Item -LiteralPath (Join-Path $report $name)).Length -lt 100) { throw "Missing report $name" }
    }
    $hits = Import-Csv -LiteralPath (Join-Path $report 'frames.csv') | Where-Object { $_.visible_trigger -eq '1' }
    if ($hits.Count -ne 48) { throw 'Lighting replay did not match the 48 synthetic hits.' }
    $n = 0
    foreach ($frame in $hits) {
        $onset = if ($n -lt 16) { 500 + 500*$n } elseif ($n -lt 32) { 8500 + 250*($n-16) } else { 12500 + 125*($n-32) }
        if ([int]$frame.ms -lt $onset -or [int]$frame.ms -gt $onset + 40) { throw "Unexpected display time for hit $n" }
        $n++
    }
    foreach ($name in 'LICENSE','NOTICE') { Copy-Item -LiteralPath (Join-Path $root $name) -Destination $out }
    $guide=Join-Path $root 'docs/klyra'
    Copy-Item -LiteralPath (Join-Path $guide 'THIRD-PARTY-NOTICES.txt') -Destination $out
    Copy-Item -LiteralPath (Join-Path $guide 'quickstart.txt') -Destination (Join-Path $out '先读我.txt')
    foreach ($doc in 'guide.md','migration.md','privacy.md','validation.md','guide.en.md') {
        Copy-Item -LiteralPath (Join-Path $guide $doc) -Destination (Join-Path $out $doc)
    }
    $screenDir = Join-Path $out 'images'
    New-Item -ItemType Directory -Path $screenDir | Out-Null
    foreach ($name in 'setup-install','setup-update','setup-uninstall','setup-erase','setup-progress','setup-en-install','setup-en-remove') {
        Copy-Item -LiteralPath (Join-Path $shots "$name.png") -Destination $screenDir
    }
    foreach ($name in 'signal-lines','signal-bars','signal-halo','signal-bands','signal-waiting','ambient-wheel','ambient-drift','ambient-order') {
        Copy-Item -LiteralPath (Join-Path $shots "$name.png") -Destination $screenDir
    }
    foreach ($name in 'home','home-player','home-wave','home-history','sources','source-options','cycle-colors','breathe-colors','flow-custom','lights','sound','lab','list','album','settings','updates','about','looks','save-look','scenes','feedback','setup','welcome','english-Home','english-Settings','english-flow','light-settings','data','license','update-download','update-verified','keyboard','settings-scroll','startup','rules') {
        Copy-Item -LiteralPath (Join-Path $shots "$name.png") -Destination (Join-Path $screenDir "$name.png")
    }
    if (Get-ChildItem -LiteralPath $out -Recurse -File -Filter '*.dll') { throw 'Portable bundle must not include a driver or runtime DLL.' }
    Get-ChildItem -LiteralPath $out -File -Recurse |
        Sort-Object FullName | ForEach-Object {
            $value = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
            "$value  $($_.FullName.Substring($out.Length+1).Replace('\','/'))"
        } | Set-Content -LiteralPath (Join-Path $out 'SHA256SUMS.txt') -Encoding UTF8
    Compress-Archive -LiteralPath $out -DestinationPath "$out.zip" -CompressionLevel Optimal
    $releaseTag = if ($version.Contains('-preview.')) {"rust-v$version"} else {"v$version"}
    Write-Output "Klyra release   $releaseTag"
    Write-Output "Klyra directory  $out"
    Write-Output "Klyra archive    $out.zip"
    if ($PassThru) { [pscustomobject]@{KlyraBundle=$out;Archive="$out.zip";Tag=$releaseTag;Version=$version} }
}
finally {
    Pop-Location
    $env:CARGO_HOME = $oldCargo
    $env:RUSTUP_HOME = $oldRustup
    $env:PATH = $oldPath
    $env:CLEVO_FLOW_SHOTS = $oldShots
}
