# QR Logo

Công cụ nhỏ cho Windows: dán link, chọn logo, bấm lưu là có QR code có logo ở giữa.
Không cần cài gì, chỉ 1 file `.exe`.

## Tải về

Vào trang [Releases](../../releases/latest), tải `qr-logo.exe` rồi double-click.

> **Windows hiện cảnh báo "Windows protected your PC"?** File chưa được ký số nên SmartScreen cảnh báo
> với mọi phần mềm ít người tải. Bấm **More info → Run anyway**.
> Muốn chắc file không bị sửa, so SHA256 của file với `qr-logo.exe.sha256` cùng trang Releases
> (`Get-FileHash qr-logo.exe` trong PowerShell).

## Cách dùng

1. Dán link hoặc nội dung vào ô trên cùng, QR hiện ngay ở bên dưới.
2. (Tuỳ chọn) bấm **Chọn logo…** (png/jpg), kéo thanh **cỡ logo** nếu cần.
3. Tick định dạng muốn xuất (**PNG**, **JPG**, **SVG**, chọn nhiều được), bấm **Lưu…** rồi chọn thư mục.
   - PNG / JPG: 4 file `qr_original_size`, `qr_400x400`, `qr_800x800`, `qr_1200x1200`.
   - SVG: 1 file `qr.svg`, phóng to không vỡ (các ô là vector; logo là ảnh nhúng nên vẫn là bitmap).

Mức sửa lỗi cao nhất (H) nên logo che giữa vẫn quét được. Logo tối đa 25% cạnh ảnh; to hơn sẽ khó quét.
Hãy dùng điện thoại quét thử trước khi in.

## Tự build

```
cargo test
cargo run --release
```

Cần Rust (edition 2024). `cargo run --example make_sample_logo` tạo lại logo mẫu trong `assets/`.

## Phát hành

Push tag `v*` (vd `v0.1.0`): GitHub Actions chạy test, build exe và đính vào Releases.

## License

MIT
