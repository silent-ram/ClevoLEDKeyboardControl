[CmdletBinding()]
param(
    [string]$ExpectedVersion = '',
    [switch]$RequireDesktop
)
# Read-only post-install diagnostics. Do not open the busy RGB pipe,
# load a driver, contact an audio device or change any startup settings.
$ErrorActionPreference = 'Stop'
$root = Join-Path ([Environment]::GetFolderPath('ProgramFiles')) 'Klyra'
$exe = Join-Path $root 'Klyra.exe'
$dll = Join-Path $root 'InsydeDCHU.dll'
$record = Join-Path $root 'migration-v1.json'
$log = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'Klyra\setup.log'
$old = Get-CimInstance Win32_Service -Filter "Name='ClevoLEDKeyboardControlService'"
$service = Get-CimInstance Win32_Service -Filter "Name='ClevoLightingFlow'"
$failures = [System.Collections.Generic.List[string]]::new()
function Test-FlowCondition([bool]$Success, [string]$Label) {
    if ($Success) {
        Write-Output "[OK] $Label"
    } else {
        Write-Output "[FAIL] $Label"
        $failures.Add($Label)
    }
}
Test-FlowCondition ($null -ne $service) '已注册 Klyra 服务'
if ($service) {
    Test-FlowCondition ($service.State -eq 'Running' -and $service.ProcessId -gt 0) 'Klyra 服务正在运行'
    Test-FlowCondition ($service.PathName -eq ('"' + $exe + '" --service')) '服务指向已安装的 EXE'
    Test-FlowCondition ($service.StartMode -eq 'Auto') 'Klyra 服务已设为自动启动'
    Test-FlowCondition ($service.DisplayName -like 'Klyra*') '键盘服务的显示名为 Klyra'
}
Test-FlowCondition ($null -eq $old) '经典版服务已移除'
Test-FlowCondition (!(Test-Path -LiteralPath 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\ClevoLEDKeyboardControl')) '经典版卸载入口已移除'
Test-FlowCondition (Test-Path -LiteralPath $exe -PathType Leaf) '已安装 Rust 主程序'
Test-FlowCondition ((Test-Path -LiteralPath $dll -PathType Leaf) -and (Get-Item -LiteralPath $dll).Length -gt 0) '厂商驱动副本存在'
Test-FlowCondition ((Test-Path -LiteralPath $record -PathType Leaf) -and ((Get-Content -LiteralPath $record -Raw -Encoding UTF8 | ConvertFrom-Json).version -eq 1)) '服务恢复记录可读取'
if (Test-Path -LiteralPath $exe -PathType Leaf) {
    $version = (Get-Item -LiteralPath $exe).VersionInfo.ProductVersion
    $meta = (Get-Item -LiteralPath $exe).VersionInfo
    Test-FlowCondition ($meta.ProductName -ceq 'Klyra' -and $meta.FileDescription -ceq 'Klyra' -and $meta.OriginalFilename -ceq 'Klyra.exe' -and $meta.InternalName -ceq 'Klyra') '进程名称与文件属性为 Klyra'
    $run=(Get-ItemProperty -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -ErrorAction SilentlyContinue).ClevoLightingFlow
    if ($run) {Test-FlowCondition ($run -eq ('"'+$exe+'" --background')) '现有登录启动项指向 Klyra.exe'}
    if ($ExpectedVersion) { Test-FlowCondition ($version -eq $ExpectedVersion) "安装版本为 $ExpectedVersion" }
    $check = Start-Process -FilePath $exe -ArgumentList '--check' -WindowStyle Hidden -Wait -PassThru
    Test-FlowCondition ($check.ExitCode -eq 0) '安装目录中的程序通过只读自检'
    $remove = Get-ItemProperty -LiteralPath 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\ClevoLightingFlow' -ErrorAction SilentlyContinue
    Test-FlowCondition ($remove.InstallLocation -eq $root) '安装目录登记为 Klyra'
    Test-FlowCondition ($remove.DisplayIcon -eq $exe) '卸载入口使用新版图标'
    Test-FlowCondition ($remove.DisplayName -eq 'Klyra' -and $remove.DisplayVersion -eq $version -and $remove.UninstallString -eq ('"' + $exe + '" --uninstall')) 'Windows 卸载信息与程序版本一致'
    $shortcut = Join-Path ([Environment]::GetFolderPath('CommonPrograms')) 'Klyra.lnk'
    Test-FlowCondition (Test-Path -LiteralPath $shortcut -PathType Leaf) '开始菜单快捷方式存在'
    if (Test-Path -LiteralPath $shortcut -PathType Leaf) {
        $shell = New-Object -ComObject WScript.Shell
        Test-FlowCondition ($shell.CreateShortcut($shortcut).TargetPath -eq $exe) '开始菜单指向已安装的 Klyra'
        Test-FlowCondition ($shell.CreateShortcut($shortcut).IconLocation -eq ($exe+',0')) '开始菜单使用新版图标'
    }
}
if ($RequireDesktop) {
    $session = (Get-Process -Id $PID).SessionId
    $desktop = Get-Process -Name 'Klyra' -ErrorAction SilentlyContinue | Where-Object {
        $_.SessionId -eq $session -and $_.Path -eq $exe -and $_.Responding
    }
    Test-FlowCondition ($null -ne $desktop) '当前用户会话中的 Klyra 程序正在响应'
}
if ($failures.Count) {
    if (Test-Path -LiteralPath $log -PathType Leaf) { Get-Content -LiteralPath $log -Encoding UTF8 -Tail 3 }
    throw "有 $($failures.Count) 项未通过。此检查没有更改服务和配置。"
}
