# 🐱 Pili — Thú Cưng Dịch Thuật Màn Hình Siêu Mượt (Pure Rust)

**Pili** là ứng dụng **Desktop Pet (Shimeji) + Dịch màn hình OCR + Dịch nhanh Clipboard + Phụ đề trực tiếp (Live Subtitle Box) + Từ điển IPA** viết hoàn toàn bằng **Pure Rust (`eframe`/`egui`)**.

- ⚡ **Siêu nhẹ & mượt 60fps**: ~25MB RAM, khởi động tức thì, file `.exe` duy nhất chỉ ~10–15MB, không cần cài Python hay runtime bên ngoài.
- 🆓 **100% Miễn phí dùng ngay**: Tích hợp sẵn Google Translate Free, Lingva, MyMemory, từ điển Anh–Anh kèm phiên âm IPA & phát âm, và tùy chọn AI nội bộ **Ollama**.
- ☁️ **Hỗ trợ Microsoft Azure Translator Free F0 (2.000.000 ký tự/tháng miễn phí)**: Chất lượng dịch tự nhiên hàng đầu, hỗ trợ từ điển song ngữ, tự động ưu tiên khi nhập key và tự fallback sang engine miễn phí nếu hết quota hoặc mất mạng.
- 👁️ **OCR gốc Windows 10/11 siêu tốc**: Dùng trực tiếp `Windows.Media.Ocr` tích hợp sẵn của Windows (không cần cài thêm Tesseract), tự tiền xử lý ảnh Dark Mode / chữ nhỏ, và tự fallback sang Tesseract trên Linux.
- 🇻🇳 **Tiếng Việt sắc nét tuyệt đối**: Đóng gói sẵn font `Noto Sans` (OFL) ngay trong file thực thi — hiển thị hoàn hảo mọi dấu tiếng Việt (`ă â đ ê ô ơ ư ắ ệ ự…`) và phiên âm IPA trên mọi máy tính.

> **Lưu ý về phiên bản cũ:** Phiên bản nguyên mẫu viết bằng Python / PySide6 đã được lưu trữ trọn vẹn tại nhánh git [`archive/python-pyside6`](../../tree/archive/python-pyside6).

---

## ✨ Tính năng nổi bật

| Nhóm tính năng | Chi tiết |
|---|---|
| 🐾 **Desktop Pet 60fps** | 3 skin chibi HiDPI vẽ sắc nét (`mochi_cat`, `shiba_pup`, `pixel_slime`) + nạp skin Shimeji tùy chỉnh (`.png` / `.gif`), đi dạo trên thanh taskbar, kéo thả có trọng lực, tự ngủ (`Zzz`), chế độ **Ghost** xuyên suốt khi tập trung, nhắc uống nước/nghỉ mắt. |
| ✂️ **Khoanh vùng dịch (Snip OCR)** | Nhấn `Alt+Q` hoặc nhấp đúp vào Pet để đóng băng màn hình (hỗ trợ đa màn hình & HiDPI), kéo chọn vùng chữ bất kỳ → OCR + dịch tức thì, hỗ trợ cả **Dịch đè tại chỗ (In-Place Overlay)**. |
| 📋 **Dịch Clipboard & Double `Ctrl+C`** | Nhấn `Alt+T` hoặc bấm **`Ctrl+C` hai lần nhanh** (trong 450ms) để dịch ngay cả **văn bản lẫn ảnh chụp trong Clipboard**! |
| 🎬 **Khung phụ đề trực tiếp (Live Box)** | Nhấn `Alt+L` mở khung rỗng trong suốt đặt lên video/game/truyện tranh → tự phát hiện khung hình thay đổi (`images_changed`) để chỉ OCR + dịch khi chữ đổi, tiết kiệm tài nguyên tối đa. |
| 📖 **Từ điển IPA & Sổ từ Anki** | Tra từ đơn tự động hiển thị phiên âm IPA, từ loại, nghĩa, ví dụ, đồng nghĩa, nút nghe phát âm 🔊, lưu lịch sử SQLite offline (cache siêu nhanh), đánh dấu ⭐ và xuất **CSV / Anki TSV**. |
| 🤖 **AI nội bộ (Ollama)** | Tùy chọn kết nối Ollama chạy ngay trên máy (`http://localhost:11434`, mặc định `qwen2.5:3b`) cho bản dịch tự nhiên, bảo mật 100% offline. |

---

## ⌨️ Bảng phím tắt mặc định

Tất cả phím tắt có thể tùy chỉnh trong **Cài đặt** (`~/.pil_translation/config.json`):

| Phím tắt | Chức năng |
|---|---|
| `Alt + Q` | **Khoanh vùng dịch** (Snip-to-Translate trên màn hình) |
| `Alt + T` | **Dịch Clipboard thông minh** (tự nhận diện chữ hoặc ảnh) |
| `Ctrl + C` × 2 | **Dịch nhanh Double-Copy** (bấm 2 lần liên tiếp trong 450ms) |
| `Alt + L` | Bật/tắt **Khung phụ đề Live** (Live Subtitle Box) |
| `Alt + I` | Mở hộp **Nhập nhanh để dịch** (Quick Input, nhấn `Ctrl+Enter` để dịch) |
| `Alt + G` | Bật/tắt **Chế độ Ghost** (làm mờ Pet khi làm việc/chơi game) |
| Nhấp đúp Pet | Kích hoạt nhanh **Khoanh vùng dịch** |
| Chuột phải Pet | Mở menu nhanh (đổi skin, mở Lịch sử, Cài đặt, Ẩn xuống khay hệ thống) |

---

## ☁️ Hướng dẫn kích hoạt Microsoft Azure Translator Free F0 (2M ký tự/tháng miễn phí)

Pili hoạt động miễn phí 100% ngay khi mở mà **không cần API key**. Nếu muốn chất lượng dịch mượt mà hơn nữa (kèm từ điển song ngữ chính xác) hoàn toàn miễn phí lên tới **2.000.000 ký tự mỗi tháng**, bạn chỉ cần làm 4 bước sau:

1. **Đăng nhập Azure Portal**: Truy cập [portal.azure.com](https://portal.azure.com) bằng tài khoản Microsoft (gói **Free F0** miễn phí 2 triệu ký tự/tháng).
2. **Tạo tài nguyên Translator**: Nhấn **Create a resource** → tìm **Translator** → nhấn **Create** → chọn Region gần Việt Nam như **`Southeast Asia`** (`southeastasia`) và tại mục **Pricing tier** nhớ chọn **`Free F0 (2M chars/month)`**.
3. **Lấy Key & Region**: Sau khi tạo xong, mở mục **Keys and Endpoint** ở thanh bên trái → sao chép **KEY 1** và **Location/Region** (ví dụ `southeastasia`).
4. **Dán vào Pili & Test**: Mở **Cài đặt** trong Pili → thẻ **Engine, Azure F0 & OCR** → dán Key + chọn Region → bấm **"Test kết nối Azure"** → bấm **Lưu**. Khi đã cấu hình Key, Pili tự động ưu tiên **Azure F0** trước và luôn giữ sẵn các engine miễn phí làm dự phòng!

> **Tùy chọn biến môi trường (CLI/Dev):** Bạn cũng có thể cấu hình qua biến môi trường mà không cần lưu key vào file JSON:
> ```bash
> export AZURE_TRANSLATOR_KEY="<your-key>"
> export AZURE_TRANSLATOR_REGION="southeastasia"
> # Tùy chọn endpoint riêng nếu dùng custom domain:
> export AZURE_TRANSLATOR_ENDPOINT="https://api.cognitive.microsofttranslator.com"
> ```

---

## 🎭 Hướng dẫn thêm Skin Shimeji tùy chỉnh (PNG / GIF)

Ngoài 3 skin có sẵn (`mochi_cat`, `shiba_pup`, `pixel_slime`), bạn có thể tạo một thư mục chứa ảnh `.png` hoặc ảnh động `.gif` cho từng trạng thái của Pet:

```text
my-shimeji-skin/
├── idle.png     (hoặc idle.gif — bắt buộc, dùng làm fallback cho trạng thái thiếu)
├── walk.gif     (hoặc walk.png)
├── sleep.gif    (hoặc sleep.png)
├── think.png    (hoặc think.gif)
├── drag.png     (hoặc drag.gif)
└── speak.gif    (hoặc speak.png)
```

Sau đó mở **Cài đặt → Con Pet**, chọn đường dẫn tới thư mục `my-shimeji-skin/` và lưu lại!

---

## 🤖 Tùy chọn dịch bằng AI cục bộ với Ollama

1. Cài [Ollama](https://ollama.com) và tải mô hình nhẹ hỗ trợ tốt tiếng Việt:
   ```bash
   ollama pull qwen2.5:3b
   ```
2. Trong Pili → **Cài đặt → Engine, Azure F0 & OCR**, bật **Ollama Local**, giữ URL `http://localhost:11434` và model `qwen2.5:3b`, rồi nhấn **Lưu**.

---

## 🛠️ Cài đặt & Chạy từ mã nguồn (Rust)

### Yêu cầu hệ thống
- **Rust stable** (cài qua [rustup.rs](https://rustup.rs))
- **Windows 10/11**: Không cần cài thêm gì! OCR gốc Windows (`Windows.Media.Ocr`) và khay hệ thống hoạt động sẵn.
- **Ubuntu / Debian Linux**: Cài các thư viện đồ họa, khay hệ thống và Tesseract OCR:
  ```bash
  sudo apt-get update && sudo apt-get install -y \
    libgtk-3-dev libayatana-appindicator3-dev libxdo-dev \
    libxcb-shape0-dev libxcb-xfixes0-dev libxcb-render0-dev libxcb-randr0-dev \
    libxkbcommon-dev libdbus-1-dev libgl1-mesa-dri libssl-dev pkg-config \
    tesseract-ocr tesseract-ocr-eng tesseract-ocr-vie
  ```

### Chạy ứng dụng & Build bản Release

```bash
# Chạy bản tối ưu tốc độ 60fps
cargo run --release

# Build file thực thi độc lập (~10-15MB trên Windows: target/release/pili-translator.exe)
cargo build --release
```

### Tải bản Windows `.exe` dựng sẵn từ GitHub Actions

Mỗi lần đẩy mã lên nhánh `main`, workflow [`.github/workflows/build.yml`](.github/workflows/build.yml) sẽ tự động chạy `clippy`, toàn bộ bộ kiểm thử và đóng gói artifact **`PiliTranslator-Windows-Rust-exe`** chứa file `PiliTranslator.exe` chạy ngay không cần cài đặt.

### Các cờ dòng lệnh (CLI Flags)

```bash
pili-translator --skin shiba_pup            # Chọn skin khi mở (mochi_cat | shiba_pup | pixel_slime)
pili-translator --config ./my-config.json   # Dùng file cấu hình riêng
pili-translator --no-hotkeys                # Tắt đăng ký phím tắt toàn cục
pili-translator --debug                     # Bật log chi tiết (tracing debug)
pili-translator --smoke-test --no-hotkeys   # Tự kiểm tra không cần màn hình (CI/headless)
pili-translator --render-previews ./out     # Xuất ảnh PNG sprite sheet 3 skin & panel UI
```

---

## 🧪 Kiểm thử & Chất lượng mã

```bash
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
cargo run -- --smoke-test --no-hotkeys
```

## 📄 Giấy phép

Phát hành theo giấy phép **GPL-3.0-or-later** (xem tệp [`LICENSE`](LICENSE)). Font chữ đóng gói `NotoSans-Regular.ttf` tuân theo giấy phép SIL Open Font License 1.1 (`assets/fonts/OFL-LICENSE.txt`).
