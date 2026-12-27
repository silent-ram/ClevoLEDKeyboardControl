<div align="center">

<img src="assets/klyra.svg" width="78" alt="Klyra">

# Klyra

Single-zone RGB keyboard lighting for Windows · Rust and Direct2D

[简体中文](README.md) · **English** · [User guide](docs/klyra/guide.en.md) · [Report a problem](https://github.com/silent-ram/Klyra/issues)

</div>

![Klyra with a live audio graph and keyboard preview](docs/klyra/images/english-Home.png)

Klyra is the Rust successor to [ClevoLEDKeyboardControl](https://github.com/silent-ram/ClevoLEDKeyboardControl), maintained by silent-ram. Pick an everyday effect and bind an app. Its playback drives the keyboard and silence brings your everyday lighting back.

## Get started

**[Download the Windows x64 installer](https://github.com/silent-ram/Klyra/releases/latest/download/KlyraSetup.exe)** · [Latest release and complete ZIP](https://github.com/silent-ram/Klyra/releases/latest) · [Build locally](docs/contributing/build.md)

The installer is unsigned. A SHA-256 checksum is available on the release page. [Classic v3.6.0](https://github.com/silent-ram/ClevoLEDKeyboardControl/releases/tag/v3.6.0) remains available separately.

- Run `KlyraPreview.exe` in the Windows x64 bundle for a window-only preview. Preview mode does not write to hardware, save settings or submit usage events.
- Run `KlyraSetup.exe` to install the app and keyboard service. Administrator approval is required. Read the [upgrade notes](docs/klyra/guide.en.md#upgrading-from-classic) if you use Classic.
- Use Windows 10 or 11 x64, a supported single-zone Clevo RGB keyboard and the Control Center driver for your model. All keys share one color at a time. The OEM driver is not included.

## Make it yours

Choose an effect and its palette in Lights. On Home, select an app or system audio, turn on Music mode, and choose how long silence should last before returning to everyday lighting. Drag the graph to review a moment while the keyboard preview stays live.

| Audio bands | Color drift |
| --- | --- |
| ![Bass, mid and high levels](docs/klyra/images/signal-en-bands.png) | ![Gradient controls](docs/klyra/images/english-flow.png) |

Use Compare & tune to compare two settings against the same input. Audio analysis runs locally using playback audio. Optional usage statistics can be turned off at first launch or in Settings.

[Privacy and settings](docs/klyra/guide.en.md#settings-and-privacy) · [Contributing](CONTRIBUTING.md) · [GNU GPL v3](LICENSE) · [Copyright and changes](NOTICE) · [Third-party licenses](docs/klyra/THIRD-PARTY-NOTICES.txt)
