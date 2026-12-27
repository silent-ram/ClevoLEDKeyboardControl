# 构建与代码地图

## Windows 开发环境

使用 Windows x64、PowerShell 7、Rust stable、Clippy、Windows SDK 和 Visual Studio 的 C++ x64 构建工具。构建本身不需要厂商 DLL。

```powershell
cargo test --locked --release --all-targets
cargo test --locked --manifest-path native/windows/Cargo.toml
cargo clippy --locked --manifest-path native/windows/Cargo.toml --all-targets -- -D warnings
cargo run --locked --release --manifest-path native/windows/Cargo.toml -- --preview
```

在有播放设备的 Windows 电脑上，额外运行以下命令。

```powershell
cargo test --locked --manifest-path native/windows/Cargo.toml -- --include-ignored
cargo run --locked --release --example replay -- study target/flow/study --studio
```

本机直接打包使用 `pwsh -File scripts/release-klyra.ps1 -WithAudioDevices`。没有播放设备时可以省略最后一个开关。[完整发布说明](release.md)

## 代码地图

| 目录 | 负责内容 |
| --- | --- |
| [native/flow.rs](../../native/flow.rs) | 日常灯效、音乐接管、无声逻辑、夜间与空闲规则 |
| [native/lighting.rs](../../native/lighting.rs) | 颜色插值、亮度换算、灯效曲线和键盘编码 |
| [native/music](../../native/music) | 节拍、频段、动态亮度与自适应检测 |
| [native/windows/src/view](../../native/windows/src/view) | 原生视图、交互区域、颜色编辑、设置和本地化 |
| [native/windows/src/desktop](../../native/windows/src/desktop) | 消息分发、原生输入框、撤销和文件操作 |
| [native/windows/src/online](../../native/windows/src/online) | 发布源、HTTPS 下载、文件校验和统计回执 |
| [native/windows/src/setup](../../native/windows/src/setup) | 经典版迁移、安装窗口、服务控制和失败恢复 |
| [tests](../../tests) 与 [examples](../../examples) | 离线引擎测试和带标注的逐帧回放 |

根目录 Cargo 包是灯效与音频引擎，Windows 桌面应用使用独立的 Cargo 包。经典版保留在 [ClevoLEDKeyboardControl](https://github.com/silent-ram/ClevoLEDKeyboardControl)。

## 诊断与离屏截图

- `--check` 执行只读自检，不安装、不连接统计服务。
- `--check-releases` 只检查公开发布源。退出码 0 表示最新，1 表示网络或解析失败，2 表示未找到适用发布，3 表示有可核验的更新，4 表示需手动访问发布页。
- 设置 `$env:CLEVO_FLOW_SHOTS` 为输出目录后运行 Windows 测试即可生成界面图。更新文档插图时只复制合成状态生成的文件。
- `pwsh -File scripts/klyra-notices.ps1 -Check` 核对依赖许可。依赖变更后运行不带 `-Check` 的同名脚本并复核差异。
