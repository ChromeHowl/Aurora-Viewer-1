# Windows installer (Aurora Viewer +)

**Aurora Viewer +** is a personal build of Aurora Viewer with the changes
of this fork. It is not an official release (see
[TRADEMARKS.md](../TRADEMARKS.md)).

The installer carries the **finished viewer**: users compile nothing and
download nothing. An earlier version built the viewer on the user's PC
(20-60 minutes, 20 GB, and it failed on some PCs); that engine is gone.

## For users

Run `AuroraViewerPlus-Setup.exe` (SmartScreen may say the program is not
recognised, because it is not signed: *More info*, then *Run anyway*). Pick
a folder (default `%LOCALAPPDATA%\Programs\AuroraViewerPlus`, no
administrator rights), then start the viewer. Setup installs Microsoft's
Visual C++ runtime when it is missing (Windows asks for permission).

**Updating:** run the newer Setup over the old one. It keeps the settings,
chat logs and cache, which live outside the install folder, and removes the
old build folder and shortcuts of the build-on-your-PC installer.

## For the maintainer: making an installer

1. Build a **clean** viewer from the fork's `main`: a plain checkout with
   no local patch applied (a private patch must never ship):
   `cargo build --release --locked -p aurora-viewer`.
2. Stage the payload in `installer\payload\` (not committed):
   - `viewer\aurora-viewer.exe`, `viewer\assets\`, `viewer\LICENSE`,
     `viewer\NOTICE.md`, `viewer\README.md`;
   - `vc_redist.x64.exe` from https://aka.ms/vs/17/release/vc_redist.x64.exe.
3. `$env:INSTALLER_VERSION = "0.9.15-plus.YYYYMMDD"`, then
   `iscc installer\AuroraFD.iss`. Output:
   `installer\output\AuroraViewerPlus-Setup.exe`.

Uninstalling removes the install folder and, only if the user says yes, the
viewer data (as the viewer's own `--uninstall` does).
