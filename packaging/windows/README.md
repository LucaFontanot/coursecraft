# Windows packaging

Installer script for the Windows release (Inno Setup), used by `.github/workflows/release.yml`.
Portable zip: built by the "Package for Windows (portable)" step in `.github/workflows/release.yml` (`coursecraft.exe`, licences and [`portable.txt`](portable.txt)). `portable.txt` beside the exe turns on portable mode: settings and autosaves go to `CourseCraftData` beside it (`apps/coursecraft/src/prefs.rs`), and the update check offers the portable zip.
