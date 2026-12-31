# Festival Gift Studio — Standalone Pro Edition

Ứng dụng desktop Windows độc lập (không phụ thuộc Launcher), **Pro vĩnh viễn**, tích hợp trực tiếp:

1. **Tracking TikTok LIVE Realtime nội bộ**: Nhập `@username` trực tiếp trong tab **Sự kiện LIVE** để nhận quà tặng, combo, avatar, lượt tim và số người xem theo thời gian thực; tự đồng bộ mượt sang **OBS Browser Source (720×1280 trong suốt)**.
2. **Pro vĩnh viễn (100% tính năng mở khóa)**: Đầy đủ 43 mẫu cây 3D xoay 360° (23 Thông Noel 3D + 20 Mai/Đào Tết 3D), 5 hiệu ứng mốc tim (Tuyết/Hoa mai rơi, Dải sáng xoắn dọc thân, Bão sao, Bùng sáng đỉnh sao, Xoay lung linh), 3 bảng màu giao diện Tết (Đỏ Son / Ngọc Bích / Hoàng Kim), tải ảnh/video tùy chỉnh, xuất PNG trong suốt `1080×1920`, không giới hạn quà LIVE đồng thời.
3. **Quản lý mùa độc quyền từ GitHub Raw (`config/flags.json`)**: Chỉ hiển thị **duy nhất 1 mùa tại một thời điểm** (Noel **hoặc** Tết — không bao giờ hiển thị song song).
4. **Kho tài nguyên mã hóa chống đánh cắp (`.fgspack` v2)**: Toàn bộ ảnh PNG 2D, thumbnail 3D, `three.min.js` và 43 mô hình cây 3D được mã hóa `Zlib + AES-256-GCM + HMAC-SHA256`, lưu trên GitHub Releases (`assets-v1.0.0`). Ứng dụng chỉ tải đúng gói mùa đang bật về `%LOCALAPPDATA%\FestivalGiftStudio\vault\` ở dạng mã hóa và giải mã **thuần trong RAM** khi hiển thị.
5. **Tự động cập nhật từ GitHub (`config/version.json`)**: Kiểm tra bản mới từ GitHub Raw, tải từ GitHub Releases, xác thực **SHA-256 + chữ ký số Ed25519**, thay thế file `.exe` nguyên tử kèm cơ chế rollback `.bak` và giữ nguyên toàn bộ cấu hình người dùng.

---

## Điều khiển chủ đề mùa từ xa (`config/flags.json`)

Chỉnh trực tiếp tệp [`config/flags.json`](config/flags.json) trên nhánh `main` của repo này — ứng dụng sẽ tự đồng bộ khi khởi động hoặc sau mỗi 15 phút:

- **Chỉ bật Tết** (ẩn hoàn toàn Noel):
  ```json
  "seasons": { "noel": false, "tet": true },
  "activeSeason": "tet"
  ```
- **Chỉ bật Noel** (ẩn hoàn toàn Tết):
  ```json
  "seasons": { "noel": true, "tet": false },
  "activeSeason": "noel"
  ```
- **Bảo trì / Tạm ngưng**:
  ```json
  "maintenance": { "enabled": true, "message": "Đang cập nhật mùa mới…" }
  ```

---

## Đóng gói tài nguyên mã hóa & phát hành bản mới

```powershell
# 1. Đóng gói kho tài nguyên mã hóa .fgspack (từ thư mục nguồn raw assets cục bộ)
.\native\target\release\pack-vault.exe pack --src-assets "<path-to-raw-assets>" --out ".\dist\assets" --version 1.0.0

# 2. Build, ký số Ed25519 và tạo ZIP phát hành + cập nhật config/version.json
python tools/release_github.py --version 2.0.0 --changelog "Phiên bản độc lập Pro vĩnh viễn"
```

> **Lưu ý bảo mật**: Không bao giờ commit thư mục tài nguyên gốc (PNG/JS chưa mã hóa), tệp `.fgspack` vào Git tree, hoặc khóa bí mật Ed25519 (`.pk8`). Tất cả đã được chặn trong `.gitignore`.
