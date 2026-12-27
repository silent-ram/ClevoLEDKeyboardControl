# 发布 Klyra

## 两个仓库的分工

Klyra 的源码、测试、预览版和正式版放在 [silent-ram/Klyra](https://github.com/silent-ram/Klyra)。[ClevoLEDKeyboardControl](https://github.com/silent-ram/ClevoLEDKeyboardControl) 继续保留经典版历史和升级入口。提交源码不会自动发布安装器。

| 用户 | 仓库 | 标签示例 | 发布类型 |
| --- | --- | --- | --- |
| Klyra 测试用户 | Klyra | `rust-v4.0.0-preview.4` | Pre-release，关闭 Latest |
| Klyra 正式用户 | Klyra | `v4.0.0` | 正式版，设为 Latest |
| 经典版 3.x 用户 | ClevoLEDKeyboardControl | `v4.0.0` | 迁移发布，设为 Latest |

经典版 v3.6.0 识别旧仓库 `releases/latest` 返回的数字标签。主入口失败时只读订阅第一条，旧仓库不应发布预览版。Klyra 检查两个来源，同一版本优先选择新仓库。校验文件和程序必须出自同一条发布记录。

## 本地验证

在仓库根目录打开 PowerShell 7。以下命令只会修改本地版本号和构建文件。

```powershell
pwsh -File scripts/klyra-version.ps1 4.0.0
pwsh -File scripts/release-klyra.ps1 -WithAudioDevices
```

没有播放设备时可以省略 `-WithAudioDevices`。检查测试、图标和元数据、安装器自检、校验清单、压缩包、标注鼓点和迁移结果。按[首次正式版清单](../releases/checklist.md)验证已有软件的升级路径。不要公开驱动、用户配置、安装标识或真实音频。

## 准备草稿

将对应说明写到 `docs/releases/版本号.md`。确保完整源码、图标与许可文件已提交并推送到 Klyra，并从干净目录复现构建。确认 GitHub CLI 已登录。下列命令会向 Klyra 上传草稿。

```powershell
pwsh -File scripts/release-klyra.ps1 -WithAudioDevices -Draft
```

检查草稿的提交、标签、预览属性、说明和文件，再决定何时公开。草稿脚本不会点击发布，也不会自动修改经典版仓库。

| 文件 | 用途 |
| --- | --- |
| `KlyraSetup.exe` | 手动安装和应用内升级 |
| `KlyraSetup.exe.sha256` | 第一行是 SHA-256、两个空格与文件名，第二行记录字节数 |
| `Klyra-版本-windows-x64-时间戳.zip` | 程序、预览入口、指南、许可和离线回放 |
| `ClevoLEDKeyboardControlSetup.exe` | 正式版兼容旧下载链接，与 KlyraSetup.exe 内容相同 |

## 经典版迁移发布

Klyra 正式版验证通过后，在经典版仓库另建数字标签的正式发布，说明升级范围，并指向新仓库同版本源码和说明。使用该次已经验证的安装器、兼容文件名及校验文件。不要在旧仓库另编一套二进制文件。核对两处下载内容一致，并用未修改的 v3.6.0 验证提示。旧地址仍有活跃用户时继续保留。

如果某次发布缺少可用校验信息，应用会引导用户查看发布页。SHA-256 用于校验文件内容，不能代替代码签名。
