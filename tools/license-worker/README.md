# Festival Gift Studio — Cloudflare Worker License Relay

Dịch vụ kích hoạt key miễn phí trên **Cloudflare Workers** (100.000 lượt kích hoạt/ngày miễn phí), chịu trách nhiệm:
1. Kiểm tra mã hash key trong `config/keys-registry.json` trên GitHub.
2. Tự động khóa **4 thông số phần cứng (HWID)** ngay lần kích hoạt đầu tiên và ghi lên GitHub.
3. Cho phép cùng 1 máy kích hoạt lại không giới hạn (khớp `>= 3/4` thông số HWID), chặn tuyệt đối máy khác (`403 KEY_BOUND_OTHER_MACHINE`).
4. Ký chứng chỉ bản quyền bằng khóa riêng **Ed25519** nằm an toàn trong Cloudflare Secret (tuyệt đối không nhúng token GitHub hay khóa riêng vào file `.exe`).

## Triển khai 2 phút (khi bạn sẵn sàng phát hành)

```powershell
cd tools/license-worker
npx wrangler login

# 1. Deploy Worker lần đầu lên Cloudflare (để tạo Worker trước khi nạp Secret)
npx wrangler deploy

# 2. Chuyển khóa riêng Ed25519 (.pk8) thành Base64 rồi nạp vào secret:
[Convert]::ToBase64String([IO.File]::ReadAllBytes("C:\Users\NTH\.fgs-release-keys\fgs-license-ed25519.pk8")) | npx wrangler secret put LICENSE_ED25519_PKCS8_B64

# 3. Tạo GitHub Fine-Grained PAT chỉ có quyền Contents: Read & Write trên repo PhuongOS/new-year-tree-manager
npx wrangler secret put GITHUB_TOKEN
```

Sau khi deploy xong, bạn sẽ nhận được URL dạng `https://fgs-license-worker.<ten-tai-khoan>.workers.dev`.
Cập nhật `license.activateUrl` trong `config/flags.json` thành `https://fgs-license-worker.<ten-tai-khoan>.workers.dev/activate` là toàn bộ app của khách sẽ tự nhận ngay không cần build lại!

## Chạy thử cục bộ (DEV)

```powershell
node tools/license-worker/local-dev-server.mjs
```
Server cục bộ chạy tại `http://127.0.0.1:8788/activate`, đọc/ghi trực tiếp `config/keys-registry.json` và ký bằng `C:\Users\NTH\.fgs-release-keys\fgs-license-ed25519.pk8`.
