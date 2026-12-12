<div align="center">

<img src="./Assets/icon-128.png" alt="QuickLensTranslate" width="84"/>

**English** · [Tiếng Việt](./docs/README.vi.md)

**[QuickLensTranslate](https://github.com/maxleverup/quick-lens-translate) is a lightweight, zero-key Windows screen-region translator that overlays Google Lens neural image translations 1:1 right over your screen.**

![Windows 10/11](https://img.shields.io/badge/windows-10%20%7C%2011%20x64-0078d4) [![Release v1.0.0](https://img.shields.io/badge/release-v1.0.0-brightgreen)](https://github.com/maxleverup/quick-lens-translate/releases/tag/v1.0.0) [![Setup Size](https://img.shields.io/badge/setup-347.5%20KB-0ea5e9)](https://github.com/maxleverup/quick-lens-translate/releases/tag/v1.0.0) [![License: Unlicense](https://img.shields.io/badge/license-Unlicense-lightgrey)](./LICENSE) [![Ko-fi](https://img.shields.io/badge/Ko--fi-Support%20me-FF5E5B?logo=ko-fi&logoColor=white)](https://ko-fi.com/maxleverup2)

### Main Features

<div align="left">

-   **True In-Place Image Overlay Translation:** drag across any part of your screen and see the Google-inpainted translated image rendered 1:1 pixel-for-pixel directly on top of the exact physical coordinates (`PerMonitorV2` DPI aware) — no popup webpage cluttering your workflow
-   **Zero Extra Clicks & Zero API Keys:** runs a hidden off-screen `CoreWebView2Controller` pre-warmed on `translate.google.com/?sl=auto&tl={lang}&op=images`, auto-uploading the cropped selection and extracting the translated output in RAM without saving anything to `Downloads`
-   **100+ Source Languages & 11 Quick Targets:** automatic source language detection with quick target chips (`vi`, `en`, `ja`, `zh-CN`) and full selector (`vi`, `en`, `ja`, `zh-CN`, `zh-TW`, `ko`, `fr`, `de`, `es`, `ru`, `th`) persisted in `%LOCALAPPDATA%\QuickLensTranslate\config.json`
-   **Instant Taskbar / Desktop Trigger (`QuickLensTrigger.exe`):** resident system-tray host wakes in ~50–70 ms via Win32 Named Pipe (`QuickLensTranslate.Trigger.v1`) when clicking your pinned shortcut; first launch stays quietly in the tray with a classic Windows confirmation box
-   **Configurable Global Hotkey & Tray Controls:** choose from `Ctrl+Shift+Q`, `Ctrl+Shift+W`, `Ctrl+Shift+E`, `Ctrl+Shift+R`, or disable global hotkeys directly from the system tray menu, plus an optional **Start with Windows** toggle
-   **Bilingual App UI (`EN` / `VI`):** switch interface language live between **English** and **Tiếng Việt** from the tray menu
-   **Fixed-Shape Floating Action Pill:** change target language for instant in-place re-translation without re-snipping, toggle **Original / Translated** (`Space` or double-click), **Copy** extracted text (`Ctrl+C`), or press `Esc` / click outside to dismiss
-   **Zero CAPTCHA Bypass:** if Google ever prompts for consent or verification, the hidden host surfaces cleanly so you can complete it directly

</div>

### Resource Usage & Performance

<div align="left">

-   **Tiny `347.5 KB` Installer:** single-file English Windows setup wizard (`QuickLensTranslate-Setup.exe`) using solid LZMA compression over only 7 slim runtime binaries (`~1.15 MB` uncompressed), plus `Uninstall.exe` and *Add or Remove Programs* registration
-   **Direct HWND `CoreWebView2Controller`:** eliminates both `Microsoft.Web.WebView2.Wpf.dll` and `Microsoft.Web.WebView2.WinForms.dll` entirely by parenting Chromium directly onto the hidden host HWND
-   **Zero-Lag Drag Selection:** 4-rectangle mask and cached DPI scale eliminate `CombinedGeometry` tessellation and per-move shader overhead during high-Hz mouse drags
-   **Non-Blocking UI Pipeline:** immediate `CroppedBitmap` preview while PNG encoding, Base64 conversion, image decoding, and startup dialogs run off the WPF UI thread

</div>

### Downloads

Download the latest Windows installer or portable package from **[GitHub Releases](https://github.com/maxleverup/quick-lens-translate/releases/tag/v1.0.0)**:

<div align="left">

-   **Windows Installer (`.exe`):** [`QuickLensTranslate-Setup.exe`](https://github.com/maxleverup/quick-lens-translate/releases/download/v1.0.0/QuickLensTranslate-Setup.exe) — English setup wizard installing into `%LOCALAPPDATA%\Programs\QuickLensTranslate` with Desktop & Start Menu shortcuts, optional Windows autostart, and uninstaller.
-   **Windows Portable (`.zip`):** [`QuickLensTranslate-Portable.zip`](https://github.com/maxleverup/quick-lens-translate/releases/download/v1.0.0/QuickLensTranslate-Portable.zip) — extract and run anywhere; launch `QuickLensTrigger.exe` for instant 1-click Taskbar/Desktop triggering.

Prerequisites at runtime: Windows 10/11 x64, [.NET 8 Desktop Runtime (x64)](https://dotnet.microsoft.com/en-us/download/dotnet/8.0), and Microsoft Edge WebView2 Runtime (pre-installed on Windows 11).

</div>

### Build from Source

<div align="left">

Prerequisites: .NET 8 SDK (`net8.0-windows`, x64), .NET Framework 4.8 `csc.exe` (included with Windows), and Python 3.x (for solid LZMA packaging in `build-setup.ps1`).

```powershell
# 1. Build Release binaries + 5 KB Win32 fast-trigger launcher
dotnet build .\QuickLensTranslate.csproj -c Release --no-incremental

# 2. Build 347.5 KB standalone LZMA Windows installer (QuickLensTranslate-Setup.exe)
powershell -ExecutionPolicy Bypass -File .\Installer\build-setup.ps1
```

</div>

### License

<div align="left">

Released into the public domain under **[The Unlicense](./LICENSE)**. You are free to copy, modify, publish, use, compile, sell, or distribute this software for any purpose without restriction.

</div>

</div>
