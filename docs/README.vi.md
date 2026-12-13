<div align="center">

<img src="../Assets/icon-128.png" alt="lensFW" width="84"/>

# lensFW
*(lens For Windows)*

[English](../README.md) · **Tiếng Việt**

**Dịch chữ ngay trên màn hình Windows với bộ cài chỉ 0,2 MB.**

*Nhẹ hơn hầu hết mọi bức ảnh trên thế giới, và vẫn có thể dịch toàn bộ chữ trong chúng.*

![Windows 10/11](https://img.shields.io/badge/windows-10%20%7C%2011%20x64-0078d4) [![Release v1.0.0](https://img.shields.io/badge/release-v1.0.0-brightgreen)](https://github.com/maxleverup/lensfw/releases/tag/v1.0.0) [![Setup Size](https://img.shields.io/badge/setup-210.0%20KB-0ea5e9)](https://github.com/maxleverup/lensfw/releases/tag/v1.0.0) [![License: All Rights Reserved](https://img.shields.io/badge/license-All%20Rights%20Reserved-red)](../LICENSE) [![Ko-fi](https://img.shields.io/badge/Ko--fi-Ủng%20hộ-FF5E5B?logo=ko-fi&logoColor=white)](https://ko-fi.com/maxleverup2)

**[Tải video giới thiệu](https://github.com/maxleverup/lensfw/releases/download/v1.0.0/lensFW-v3.mp4)** · 1:26 · MP4 · 1080p · 14,4 MB

### Tính năng chính

<div align="left">

-   **Dịch đè tại chỗ 1:1:** kéo chọn vùng bất kỳ để dịch và đè chữ ngay trên màn hình.
-   **Kích hoạt nhanh:** mở từ khay hệ thống, icon ghim Taskbar hoặc chọn phím tắt toàn cục (mặc định `Ctrl+Shift+E`, tùy chọn `Ctrl+Shift+Q / W / E / R`).
-   **Hơn 100 ngôn ngữ nguồn:** tự nhận diện ngôn ngữ và dịch sang Tiếng Việt, Anh, Nhật, Trung, Hàn, v.v.
-   **Thanh điều khiển gọn nhẹ:** đổi ngôn ngữ dịch tại chỗ, bật/tắt **Gốc / Dịch** (`Space`) hoặc **Chép** chữ (`Ctrl+C`).
-   **Hỗ trợ 2 ngôn ngữ:** chuyển đổi giao diện giữa **English** và **Tiếng Việt** ngay trong menu khay hệ thống.

</div>

### Khi nào bạn cần lensFW?

<div align="left">

- **Khi xem video mà không hiểu dòng chữ trên màn hình.** Tạm dừng video rồi khoanh dòng chữ đó để xem bản dịch.
- **Khi chơi game mà không hiểu phụ đề.** Khoanh phần phụ đề để biết nhân vật vừa nói gì.
- **Khi gặp một đoạn văn ngắn bằng ngôn ngữ bạn không biết.** Chỉ cần khoanh vài dòng muốn đọc, kể cả khi bạn không thể sao chép văn bản.
- **Hay đơn giản là khi đọc truyện tranh và tiểu thuyết.** Dịch lời thoại trong khung tranh hoặc một đoạn văn ngay trên trang đang đọc.

</div>

### Tốc độ dịch và mức dùng tài nguyên

<div align="left">

Trong một lần thử, lensFW mất **3,95 giây** để dịch một đoạn tiểu thuyết tiếng Trung, một khung truyện tranh tiếng Hàn và một dòng chữ tiếng Anh trên video sang tiếng Việt. Chúng tôi ghép ba vùng màn hình này vào một ảnh PNG kích thước 2256 × 404 pixel.

| Chỉ số | Kết quả |
| --- | ---: |
| Thời gian từ lúc chạy lệnh đến khi có ảnh PNG kết quả | 3,95 giây |
| CPU trung bình của tiến trình thử | 0,1% |
| RAM đỉnh của tiến trình thử (working set) | 20,9 MiB |

Máy thử dùng Intel Xeon E5-2667 v2 đời 2013, RAM DDR3 và card đồ họa Radeon RX 5500 XT.

<details>
<summary>Cách đo</summary>

| Nguồn | Bản gốc | Bản dịch tiếng Việt |
| --- | --- | --- |
| Tiểu thuyết trên Firefox | 空气很清新。 | Không khí rất trong lành. |
| Truyện tranh trên Kotatsu | 알았어! | được rồi! |
| Video tạm dừng trên TikTokPure | I don't know. | Tôi không biết. |

Chúng tôi chạy lệnh `lensFW.exe --test-image` một lần khi ứng dụng đã mở ở khay hệ thống. Đồng hồ bắt đầu lúc chạy lệnh và dừng khi có ảnh PNG đã dịch. Thời gian từ lúc thả chuột đến khi bản dịch hiện trên màn hình có thể khác.

Chúng tôi lấy 113 mẫu của riêng tiến trình thử. Mức dùng CPU trung bình được tính bằng thời gian CPU của tiến trình chia cho thời gian đo và chia tiếp cho 16 luồng xử lý. RAM đỉnh là mức bộ nhớ vật lý cao nhất ghi nhận được trong các mẫu. Cả hai chỉ số đều loại trừ ứng dụng chạy ở khay hệ thống và các tiến trình khác. Kết quả có thể thay đổi tùy ảnh, cấu hình máy và kết nối mạng.

</details>

</div>

### Hướng dẫn sử dụng

<div align="left">

1. **Mở chế độ chọn vùng.** Khi nội dung cần dịch đã hiện trên màn hình, nhấn <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>E</kbd>.

   ![Thông báo giờ tàu bằng tiếng Anh và phím tắt mặc định Ctrl + Shift + E của lensFW](./screenshots/step-1.png)

2. **Chọn ngôn ngữ đích.** Khi màn hình tối lại, chọn ngôn ngữ trên thanh công cụ phía trên. Trong ví dụ này, chọn **VI** để dịch sang tiếng Việt.

   ![Thanh ngôn ngữ của lensFW với nút VI được chọn phía trên thông báo giờ tàu](./screenshots/step-2.png)

3. **Khoanh vùng cần dịch.** Kéo chuột để bao trọn hai câu thông báo rồi thả chuột.

   ![Khung chọn bao quanh hai câu thông báo, không bao gồm số sân ga](./screenshots/step-3.png)

4. **Chờ bản dịch.** Dòng chữ **Translating…** hiện trong vùng đã chọn khi lensFW đang dịch.

   ![Trạng thái đang dịch ở giữa vùng đã chọn](./screenshots/step-4.png)

5. **Đọc bản dịch ngay tại chỗ.** Nhấn <kbd>Space</kbd> để chuyển qua lại giữa bản gốc và bản dịch.

   ![Thông báo giờ tàu đã được dịch sang tiếng Việt, bên dưới có nút Original và Copy](./screenshots/step-5.png)

</div>

### Tải xuống

Tải bản mới nhất tại **[GitHub Releases](https://github.com/maxleverup/lensfw/releases/tag/v1.0.0)**:

<div align="left">

-   **Bộ cài đặt:** [`lensFW-Setup.exe`](https://github.com/maxleverup/lensfw/releases/download/v1.0.0/lensFW-Setup.exe) (`210.0 KB`)
-   **Bản Portable:** [`lensFW-Portable.zip`](https://github.com/maxleverup/lensfw/releases/download/v1.0.0/lensFW-Portable.zip) (`213.5 KB`)

Yêu cầu Windows 10/11 (x64) với Microsoft Edge WebView2 có sẵn — không cần cài thêm .NET.

</div>

### Bản quyền

<div align="left">

**All Rights Reserved** — cho phép tải và sử dụng phần mềm; mọi hành vi sao chép, chỉnh sửa hoặc dùng lại mã nguồn phải có sự đồng ý của tác giả. Xem [LICENSE](../LICENSE).

</div>

</div>
