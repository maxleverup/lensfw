<div align="center">

<img src="./Assets/icon-128.png" alt="lensFW" width="84"/>

# lensFW
*(lens For Windows)*

**English** · [Tiếng Việt](./docs/README.vi.md)

**Translate text on your Windows screen with a 0.2 MB installer.**

*Smaller than most photos in the world, yet it can translate every word in them.*

![Windows 10/11](https://img.shields.io/badge/windows-10%20%7C%2011%20x64-0078d4) [![Release v1.0.0](https://img.shields.io/badge/release-v1.0.0-brightgreen)](https://github.com/maxleverup/lensfw/releases/tag/v1.0.0) [![Setup Size](https://img.shields.io/badge/setup-210.0%20KB-0ea5e9)](https://github.com/maxleverup/lensfw/releases/tag/v1.0.0) [![License: All Rights Reserved](https://img.shields.io/badge/license-All%20Rights%20Reserved-red)](./LICENSE) [![Ko-fi](https://img.shields.io/badge/Ko--fi-Support%20me-FF5E5B?logo=ko-fi&logoColor=white)](https://ko-fi.com/maxleverup2)

**[Download the demo video](https://github.com/maxleverup/lensfw/releases/download/v1.0.0/lensFW-v3.mp4)** · 1:26 · MP4 · 1080p · 14.4 MB

### Features

<div align="left">

-   **In-Place Translation:** drag any region on your screen to translate and overwrite text directly in place.
-   **1-Click Trigger & Hotkeys:** launch from the system tray, a pinned shortcut, or customizable global hotkeys (`Ctrl+Shift+E` default, selectable `Ctrl+Shift+Q / W / E / R`).
-   **100+ Source Languages:** auto-detects source text and translates to Vietnamese, English, Japanese, Chinese, Korean, and more.
-   **Clean Action Bar:** switch target language on the spot, toggle **Original / Translated** (`Space`), or **Copy** extracted text (`Ctrl+C`).
-   **Bilingual UI:** switch the app menu and controls between **English** and **Tiếng Việt**.

</div>

### When to use lensFW

<div align="left">

- **Watching a video?** Pause on a word or phrase you don’t understand and select it to see the translation.
- **Playing a game?** Select the subtitles to find out what a character just said.
- **Stuck on a short passage in an unfamiliar language?** Select just the lines you need, even if you can’t copy the text.
- **Or just reading for fun?** Translate a speech bubble in a comic or a paragraph in a novel without leaving the page.

</div>

### Translation speed and resource use

<div align="left">

In one test, lensFW took **3.95 seconds** to translate a Chinese novel excerpt, a Korean comic panel and an English video caption into Vietnamese. We combined the three screen regions into one 2256 × 404 PNG.

| Measurement | Result |
| --- | ---: |
| Time from command launch to output PNG | 3.95 s |
| Average CPU usage of the test process | 0.1% |
| Peak memory of the test process (working set) | 20.9 MiB |

The test PC ran an Intel Xeon E5-2667 v2 (2013), DDR3 memory and a Radeon RX 5500 XT.

<details>
<summary>How we measured it</summary>

| Source | Original text | Vietnamese translation |
| --- | --- | --- |
| Novel in Firefox | 空气很清新。 | Không khí rất trong lành. |
| Comic in Kotatsu | 알았어! | được rồi! |
| Paused video in TikTokPure | I don't know. | Tôi không biết. |

We timed one `lensFW.exe --test-image` run with the tray app already running. The timer started at command launch and stopped when the translated PNG was available. This measures file processing. The delay from mouse release to the on-screen result can differ.

We sampled the test process 113 times. CPU usage is its CPU time divided by elapsed time across 16 logical processors. The memory figure is the highest observed working set. Both figures exclude the tray app and other processes. Results can vary with the image, hardware and network connection.

</details>

</div>

### How to Use

<div align="left">

1. **Open the screen selector.** With the text you want to translate on screen, press <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>E</kbd>.

   ![English train notice with the default lensFW shortcut Ctrl + Shift + E](./docs/screenshots/step-1.png)

2. **Choose the target language.** When the screen dims, select a language on the top bar. This example uses **VI** for Vietnamese.

   ![Vietnamese selected on the lensFW language bar above the dimmed notice](./docs/screenshots/step-2.png)

3. **Select the text.** Drag a box around the two sentences, then release the mouse button.

   ![Selection around the departure time and arrival instructions, leaving the platform number outside](./docs/screenshots/step-3.png)

4. **Wait for the translation.** The selected area shows **Translating…** while lensFW processes the text.

   ![Translation in progress inside the selected area](./docs/screenshots/step-4.png)

5. **Read the translation in place.** Press <kbd>Space</kbd> to switch between the original and the translation.

   ![Vietnamese translation of the train notice with the Original and Copy controls below](./docs/screenshots/step-5.png)

</div>

### Download

Get the latest build from **[GitHub Releases](https://github.com/maxleverup/lensfw/releases/tag/v1.0.0)**:

<div align="left">

-   **Installer:** [`lensFW-Setup.exe`](https://github.com/maxleverup/lensfw/releases/download/v1.0.0/lensFW-Setup.exe) (`210.0 KB`)
-   **Portable:** [`lensFW-Portable.zip`](https://github.com/maxleverup/lensfw/releases/download/v1.0.0/lensFW-Portable.zip) (`213.5 KB`)

Requires Windows 10/11 (x64) with built-in Microsoft Edge WebView2 — no .NET runtime required.

</div>

### License

<div align="left">

**All Rights Reserved** — free to download and use; prior written permission from the author is required to copy, modify, or reuse any source code. See [LICENSE](./LICENSE).

</div>

</div>
