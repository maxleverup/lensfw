<div align="center">

<img src="../Assets/icon-128.png" alt="QuickLensTranslate" width="84"/>

[English](../README.md) · **Tiếng Việt**

**[QuickLensTranslate](https://github.com/maxleverup/quick-lens-translate) là tiện ích dịch vùng màn hình siêu nhẹ cho Windows, lấy ảnh dịch đè chữ từ Google Lens phủ trực tiếp 1:1 ngay lên màn hình.**

![Windows 10/11](https://img.shields.io/badge/windows-10%20%7C%2011%20x64-0078d4) [![Release v1.0.0](https://img.shields.io/badge/release-v1.0.0-brightgreen)](https://github.com/maxleverup/quick-lens-translate/releases/tag/v1.0.0) [![Setup Size](https://img.shields.io/badge/setup-347.5%20KB-0ea5e9)](https://github.com/maxleverup/quick-lens-translate/releases/tag/v1.0.0) [![License: Unlicense](https://img.shields.io/badge/license-Unlicense-lightgrey)](../LICENSE) [![Ko-fi](https://img.shields.io/badge/Ko--fi-Ủng%20hộ-FF5E5B?logo=ko-fi&logoColor=white)](https://ko-fi.com/maxleverup2)

### Tính năng chính

<div align="left">

-   **Phủ ảnh đã dịch trực tiếp 1:1 lên màn hình:** kéo chọn bất kỳ vùng nào trên màn hình để hiển thị ảnh đã dịch đè chữ ngay tại đúng tọa độ vật lý ban đầu (chuẩn DPI `PerMonitorV2`), không bật cửa sổ trang web Google Dịch rườm rà
-   **Không cần thao tác thừa & không cần API key:** chạy `CoreWebView2Controller` ẩn hoàn toàn ngoài màn hình với `translate.google.com/?sl=auto&tl={lang}&op=images`, tự động đẩy ảnh cắt lên và trích kết quả ngay trong RAM mà không tạo rác ở `Downloads`
-   **Nhận diện tự động 100+ ngôn ngữ & 11 ngôn ngữ đích:** có sẵn các nút chọn nhanh (`vi`, `en`, `ja`, `zh-CN`) cùng danh sách đầy đủ (`vi`, `en`, `ja`, `zh-CN`, `zh-TW`, `ko`, `fr`, `de`, `es`, `ru`, `th`), lưu cấu hình tại `%LOCALAPPDATA%\QuickLensTranslate\config.json`
-   **Kích hoạt 1 bấm từ Taskbar / Desktop (`QuickLensTrigger.exe`):** gọi lại tiến trình đang chạy ngầm ở khay hệ thống qua Win32 Named Pipe chỉ trong ~50–70 ms; lần mở đầu tiên app nằm sẵn ở khay kèm hộp thoại xác nhận Windows cổ điển
-   **Phím tắt toàn cục tùy chọn & menu khay hệ thống:** chọn `Ctrl+Shift+Q`, `Ctrl+Shift+W`, `Ctrl+Shift+E`, `Ctrl+Shift+R` hoặc tắt phím tắt toàn cục ngay trong menu chuột phải, kèm tùy chọn **Khởi động cùng Windows**
-   **Đổi ngôn ngữ giao diện (`English` / `Tiếng Việt`):** chuyển đổi trực tiếp ngôn ngữ menu khay hệ thống, khung kéo vùng và thanh công cụ nổi
-   **Thanh công cụ nổi cố định kích thước:** đổi ngôn ngữ dịch đè ngay tại chỗ không cần kéo lại, bật/tắt **Gốc / Dịch** (`Space` hoặc nhấp đúp), **Chép** chữ đã dịch (`Ctrl+C`), nhấn `Esc` hoặc bấm ra ngoài để đóng
-   **Không vượt CAPTCHA:** nếu Google yêu cầu xác minh hoặc đồng ý điều khoản, cửa sổ WebView2 tự động hiện lên để bạn tự thao tác trực tiếp

</div>

### Dung lượng & hiệu năng

<div align="left">

-   **Bộ cài chỉ `347.5 KB`:** trình cài đặt đơn file (`QuickLensTranslate-Setup.exe`) giao diện tiếng Anh nén solid LZMA cho đúng 7 tệp runtime rút gọn (`~1.15 MB` giải nén), kèm `Uninstall.exe` và đăng ký gỡ trong Windows
-   **Gắn thẳng `CoreWebView2Controller` lên HWND:** loại bỏ hoàn toàn cả `Microsoft.Web.WebView2.Wpf.dll` lẫn `Microsoft.Web.WebView2.WinForms.dll`
-   **Kéo chọn vùng mượt ở tần số quét cao:** dùng 4 hình chữ nhật làm viền tối và cache tỷ lệ DPI thay cho `CombinedGeometry` và `DropShadowEffect`
-   **Không chặn luồng giao diện:** xem trước tức thì bằng `CroppedBitmap`, đẩy toàn bộ mã hóa PNG, Base64, giải mã ảnh kết quả và hộp thoại khởi động ra luồng nền

</div>

### Tải xuống

Tải bộ cài đặt Windows hoặc bản Portable mới nhất tại **[GitHub Releases](https://github.com/maxleverup/quick-lens-translate/releases/tag/v1.0.0)**:

<div align="left">

-   **Trình cài đặt Windows (`.exe`):** [`QuickLensTranslate-Setup.exe`](https://github.com/maxleverup/quick-lens-translate/releases/download/v1.0.0/QuickLensTranslate-Setup.exe) — tự cài vào `%LOCALAPPDATA%\Programs\QuickLensTranslate`, tạo lối tắt Desktop & Start Menu, tùy chọn chạy cùng Windows và hỗ trợ gỡ sạch.
-   **Bản Portable (`.zip`):** [`QuickLensTranslate-Portable.zip`](https://github.com/maxleverup/quick-lens-translate/releases/download/v1.0.0/QuickLensTranslate-Portable.zip) — giải nén và chạy ngay; có thể ghim `QuickLensTrigger.exe` để bấm 1 phát mở ngay từ khay hệ thống.

Yêu cầu hệ thống: Windows 10/11 x64, [.NET 8 Desktop Runtime (x64)](https://dotnet.microsoft.com/en-us/download/dotnet/8.0) và Microsoft Edge WebView2 Runtime (có sẵn trên Windows 11).

</div>

### Tự build từ mã nguồn

<div align="left">

Yêu cầu: .NET 8 SDK (`net8.0-windows`, x64), .NET Framework 4.8 `csc.exe` (có sẵn trên Windows) và Python 3.x (nén LZMA trong `build-setup.ps1`).

```powershell
# 1. Build bản Release + launcher kích hoạt nhanh 5 KB
dotnet build .\QuickLensTranslate.csproj -c Release --no-incremental

# 2. Đóng gói trình cài đặt LZMA 347.5 KB (QuickLensTranslate-Setup.exe)
powershell -ExecutionPolicy Bypass -File .\Installer\build-setup.ps1
```

</div>

### Giấy phép

<div align="left">

Phát hành vào phạm vi công cộng theo giấy phép **[The Unlicense](../LICENSE)**. Bạn được tự do sao chép, chỉnh sửa, phát hành, biên dịch, bán hoặc phân phối phần mềm cho mọi mục đích mà không có bất kỳ ràng buộc nào.

</div>

</div>
