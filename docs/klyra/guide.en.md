# Klyra for Windows

Install the Control Center driver provided for your machine. Klyra supports a single RGB zone. Every key shows the same color at a given moment.

## First run

Run `KlyraSetup.exe`. Choose whether to create a desktop shortcut, start with Windows and open Klyra after setup. Confirm the Windows administrator prompt. Existing Klyra installations keep their shortcut and startup choices by default.

![Install options](images/setup-en-install.png)

To try the interface without changing settings or hardware, run `KlyraPreview.exe`. Select English in Quick start or Settings. Choose a theme and place the navigation on the left or at the top. You can change startup behavior in Quick start or under Settings › Startup & tray.

![Appearance](images/english-Settings.png)

Pick an effect in Lights. Color drift has eight looping gradients and a custom editor. Breathing, single pulses and double beats also accept saved palettes. Applying a palette keeps the current effect.

![Gradient selection](images/english-flow.png)

On Home, select System audio or bind an app. Turn on Music mode and choose the silence interval. Only the selected source can trigger a return to music. Other applications will not reset its silence timer.

When Home shows an app name, choose Flow, Bars, Halo or Bands below the visualizer. Bars follows the last two seconds of audio. Halo shows the live light output. Bands separates bass, mids and highs, falling back to volume when the source provides only a level. Klyra remembers your selection on this PC.

The dial on the daily lighting card follows the selected palette and speed. Turning off interface animations in Settings keeps the keyboard effect running.

In Music, drag the graph to review recent frames. The keyboard stays live. Use Compare & tune to try base glow, afterglow and band focus on the same input. Press Ctrl + S to save a look.

## Uninstalling

Choose Klyra in Windows Settings › Apps › Installed apps. Klyra closes automatically before removal. Clear update cache removes downloaded Klyra installers. Personal settings are kept unless you select **Also delete personal settings** and confirm again. This affects your Windows account only. Exported files, Classic data and the existing usage reporting choice are retained.

![Uninstall options](images/setup-en-remove.png)

## Upgrading from Classic

Run the installer and choose **Keep settings & upgrade**. Save unfinished edits first. The installer checks the existing installation, removes the Classic service and program, then installs and tests Klyra. Classic configuration files stay in place. Earlier Klyra settings move to the Klyra folder on first launch. The installer does not create an extra settings backup.

Existing Klyra settings take priority. The first import from Classic carries over compatible lighting, player bindings and colors. Each palette holds up to 12 colors. Recreate multi-app rules and schedules in the new version where supported. Uninstalling Klyra does not reinstall Classic.

## Settings and privacy

Scroll through Settings. Home and End jump to the top and bottom. The last group contains update checks. You choose when to download and install. Klyra verifies the file length and SHA-256 before starting setup.

The optional usage switch is on by default for new installations and can be turned off during Quick start or under Data & privacy. The existing project endpoint receives a random installation ID, version and an install, version-change or daily active event. No usage event is sent before the initial choice. Previous opt-outs are honored. Update checks contact GitHub independently.

Playback analysis runs locally. It does not open a microphone. History contains features and lighting values, not recorded audio. Exported profiles may include application paths. Local data is under `%LOCALAPPDATA%\Klyra`.

For service problems, open Device and run the check. To exit fully, right-click the tray icon and choose Quit Klyra.
