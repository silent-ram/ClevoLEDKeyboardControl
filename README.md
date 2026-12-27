<div align="center">

<img src="assets/klyra.svg" width="78" alt="Klyra">

# Klyra

Windows 单区 RGB 键盘灯光控制器 · Rust 与 Direct2D

**简体中文** · [English](README.en.md) · [使用手册](docs/klyra/guide.md) · [从经典版升级](docs/klyra/migration.md) · [问题反馈](https://github.com/silent-ram/Klyra/issues)

</div>

![音乐播放时的首页，左侧查看最近八秒的声音和灯光，右侧预览键盘](docs/klyra/images/home-player.png)

Klyra 是 [ClevoLEDKeyboardControl](https://github.com/silent-ram/ClevoLEDKeyboardControl) 的 Rust 后继版本，由 silent-ram 维护。给键盘选好平时的颜色，再指定一个应用。它有声音时灯光随节奏变化，安静一段时间后自动回到日常灯效。

## 开始使用

**[下载 Windows x64 安装包](https://github.com/silent-ram/Klyra/releases/latest/download/KlyraSetup.exe)** · [查看正式版与完整 ZIP](https://github.com/silent-ram/Klyra/releases/latest) · [从源码构建](docs/contributing/build.md)

首次安装请先确认机型支持单区 RGB，并已安装对应的 Control Center。安装包未做代码签名，发布页提供 SHA-256 校验文件。仍需经典版时可下载 [v3.6.0](https://github.com/silent-ram/ClevoLEDKeyboardControl/releases/tag/v3.6.0)。

| 使用方式 | 操作 |
| --- | --- |
| 先看效果 | 在 Windows x64 构建包中打开 `KlyraPreview.exe`。仅在窗口预览，不保存偏好、不控制键盘、不发送统计 |
| 控制键盘 | 运行 `KlyraSetup.exe`，选择桌面快捷方式、开机自启动和安装后打开，再确认 Windows 管理员授权 |
| 从经典版升级 | 先看[迁移范围](docs/klyra/migration.md)。安装器会移除原服务，保留配置，再安装 Klyra。部分规则需重新设置 |

支持 Windows 10 / 11 x64 和兼容的 Clevo 单区 RGB 键盘。厂商驱动需自行安装。单区键盘同一时刻整板显示一种颜色，多色效果按时间切换。

## 一次设置，随声音切换

1. **选日常灯效**　恒亮、柔和呼吸、流彩渐变、单拍闪烁、双拍心跳和定时轮色可选。动态灯效分别记住配色。
2. **绑定音源**　点击首页标题旁的音源，选择系统声音或指定应用。打开音乐模式，选无声多久后切回日常灯效。
3. **对比每一拍**　拖动历史图查看某一帧，右侧键盘仍跟随实时输出。进入「预览与调校」，在同一段输入上对比底光、余辉和频段。

| 日常灯效与配色 | 没有曲目信息时的声纹 |
| --- | --- |
| ![流彩色环指向键盘当前颜色](docs/klyra/images/ambient-drift.png) | ![低中高频分别显示](docs/klyra/images/signal-bands.png) |
| [编辑颜色与顺序](docs/klyra/guide.md#灯效与颜色) | [绑定音源与回看](docs/klyra/guide.md#音乐与回看) |

## 想再调细一点

![对同一组节奏信号比较原始灯光与调校结果](docs/klyra/images/lab.png)

- 没有封面时，在流线、声柱、光环和频段之间切换。只提供音量的音源会显示总音量。
- 游戏浮窗误识别窗口时，可以在「设置 → 语言与外观」开启兼容绘制。
- 声音分析在本机完成，使用播放端回环。首次使用可关闭统计，以后也可在「设置 → 数据与隐私」更改。[统计字段与文件位置](docs/klyra/privacy.md)

## 开发与许可

[构建与测试](docs/contributing/build.md) · [验证记录](docs/klyra/validation.md) · [参与开发](CONTRIBUTING.md) · [变更记录](CHANGES.md)

[GNU GPL v3](LICENSE) · [版权与修改声明](NOTICE) · [第三方许可](docs/klyra/THIRD-PARTY-NOTICES.txt)
