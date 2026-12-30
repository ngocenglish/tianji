# TianJi (天机)

Trợ lý ảo máy tính **Windows** phong cách **Thủy Mặc (Giấy tuyên · Mực tàu · Triện chu sa)** kết hợp giọng nói nữ cổ phong thời gian thực & điều khiển màn hình (lấy cảm hứng từ JARVIS + OpenAI Skydive), sử dụng **Gemini Live API (`gemini-live-1` · `v1beta` Live Interactions WebRTC)**.

## Tính năng
- **Hồn Thiên Nghi 3D Thủy Mặc (WebGL Three.js):** vòng Bát Quái 3D khắc cổ đồng + vòng Armillary đính ngọc thanh từ + lõi bát diện & dấu triện `天机` + 84 hạt khói trầm/mực tàu/bụi kim sa xoay xoáy theo giọng nói & góc di chuột (tự tạm nghỉ render khi ẩn xuống System Tray).
- **Cuốn thư 3D `TianJi Quyển`:** trục cuốn gỗ đàn hương & đầu đồng cổ, tua rua lụa chu sa đung đưa, nền tranh thủy mặc núi sương & giấy tuyên, họa tiết góc Hồi Văn, hiệu ứng mở cuộn phối cảnh 3D và gợn loang mực khi bấm nút.
- **Linh trận 3D kiểu Skydive:** vòng Enso/Bát Quái nghiêng phối cảnh 3D kèm bùng hạt cánh đào, bụi kim sa, giọt mực và nhãn giấy tuyên; khi **Phong Ấn (`Alt+X`)** hiện dấu triện đỏ `封`.
- **Khẩu lệnh rảnh tay offline (0đ API):** tích hợp Whisper tiny (chạy WASM offline trong Web Worker) nhận diện **“Bay đâu”** hoặc **“Thiên Cơ”** khi đang tĩnh tọa. Lần đầu chạy sẽ tải và cache mô hình vào máy (~40 MB). Khi nghe đúng khẩu lệnh, Thiên Cơ tự đánh thức và đáp **“Hệ thống Thiên Cơ đã sẵn sàng.”** (đổi được trong tab **Linh Thạch**).
- **Hỗ trợ LLM OpenAI-Compatible tự build (0 phụ thuộc Gemini):** vào tab **Linh Thạch** → **Nguồn trí tuệ AI** chọn **`OpenAI-Compatible / LLM tự build`** để kết nối mọi endpoint chuẩn `/v1/chat/completions` như **Ollama** (`http://localhost:11434/v1`), **LM Studio**, **vLLM**, **llama.cpp**, **LiteLLM**, **DeepSeek**, **OpenAI**, hoặc server riêng của bạn. Hỗ trợ đầy đủ Function Calling 12 công cụ Windows, tùy chọn Vision (`image_url`), nút **Kiểm tra kết nối LLM**, và **nghe lệnh tiếng Việt rảnh tay bằng Whisper cục bộ + trả lời giọng Xiaoxiao**.
- **Mặc định nghe tiếng Việt · đáp tiếng Trung cổ phong kèm phụ đề Việt:** mặc định bật chế độ **`Thuần cổ phong Trung Quốc (古风中文)`** với giọng neural Microsoft **Xiaoxiao (Natural) (Mainland)** (`zh-CN-XiaoxiaoNeural`). Trong khung chat tự hiện thêm 1 dòng *Dịch: ...* tiếng Việt nhỏ bên dưới câu tiếng Trung, còn giọng Xiaoxiao chỉ đọc thuần tiếng Trung. Có nút **Thử giọng** 1-click trong tab **Linh Thạch**.
- **Đàm đạo giọng nói 2 chiều (`gemini-live-1`)**: kết nối WebRTC trực tiếp bằng *ephemeral token* (không lộ `GEMINI_API_KEY` ra renderer), hỗ trợ ngắt lời bằng giọng nói hoặc gõ văn bản `mode: "immediate"`, tự tĩnh tọa sau `90s` im lặng để tiết kiệm chi phí.
- **Thiên Nhãn (Screen Vision)**: chụp khung hình nén dưới 44 KiB (tương thích DataChannel WebRTC), tự bỏ qua khung hình không đổi để tiết kiệm chi phí token.
- **Bộ công cụ Windows tích hợp**: mở ứng dụng/URL, quản lý cửa sổ, chỉnh âm lượng, clipboard tiếng Việt, tìm file, đọc cây UI Automation, click/gõ phím (hỗ trợ đầy đủ dấu tiếng Việt), chạy lệnh PowerShell phân cấp an toàn.
- **Bảo vệ an toàn**:
  - `Alt+Space`: Đánh thức / tạm nghỉ nhanh.
  - `Alt+X` (hoặc `Ctrl+Shift+X`): **Phong Ấn khẩn cấp (Kill-Switch)** dừng mọi thao tác.
  - Tự ngắt nếu bạn giành lại chuột vật lý.
  - Hộp thoại **Ấn Thẩm Duyệt** trước khi chạy lệnh có thể thay đổi hệ thống.

## Cài đặt & chạy nền (Bản Release Windows)

Chạy bộ cài đã đóng gói sẵn:
```
release\TianJi Setup 0.1.0.exe
```
Sau khi cài đặt:
- Ứng dụng tạo shortcut **TianJi** trên Desktop & Start Menu.
- Chạy nền gọn nhẹ ở **khay hệ thống (System Tray)**, không chiếm thanh Taskbar.
- **Tự khởi chạy nền cùng Windows** (bật/tắt được ngay trong menu chuột phải ở System Tray hoặc tab **Linh Thạch**).
- Nhấn `Alt+Space` (hoặc nhấp biểu tượng ở System Tray) để đánh thức; nhấn `⎯` trên tiêu đề **TianJi Quyển** để ẩn về khay hệ thống; `Alt+F4` chỉ ẩn về khay thay vì tắt hẳn.
- Mở lại shortcut khi app đang chạy nền sẽ tự đánh thức cửa sổ hiện có (Single Instance Lock).
- Muốn thoát hẳn: chuột phải vào icon System Tray → **Thoát hẳn TianJi**.

## Tự build lại bộ cài hoặc chạy dev

> Lưu ý: Nếu Windows chặn script `.ps1`, hãy dùng `npm.cmd` / `npx.cmd`.

```powershell
cd c:\own-project\tianji
npm.cmd install
npm.cmd start          # Chạy bản dev
npm.cmd run release    # Tạo icon + build + đóng gói release\TianJi Setup 0.1.0.exe
```

## Cấu hình Gemini API Key (Linh Thạch)
Có 2 cách:
1. Mở **Thiên Cơ Quyển** (nút `卷` cạnh Tinh Bàn) → tab **Linh Thạch** → dán Gemini API Key → nhấn **Lưu Linh Thạch** (lưu cục bộ tại `%APPDATA%\tianji\config.json`).
2. Hoặc đặt biến môi trường `GEMINI_API_KEY` trước khi chạy `npm.cmd start`.

Ngay cả khi chưa nạp API Key, bạn vẫn có thể nhấn nút **`✦`** trên thanh tiêu đề để thử hiệu ứng **Linh Trận** và âm thanh khánh ngọc.

## Kiểm tra & Build
```powershell
npm.cmd run typecheck
npm.cmd run build
npm.cmd test
```
