# RCommander

Trình quản lý file cho Windows, viết bằng Rust và egui 0.38. Bố cục: cây thư mục | 2 khung file trên/dưới | khung xem trước cao hết màn.
Trả lời người dùng bằng tiếng Việt, ngắn gọn. Repo: `tunght18189/rcommander`, nhánh `main`.

## Bản đồ mã (Grep trước, chỉ đọc vùng cần sửa)
- `app.rs`: toàn bộ giao diện (file rất lớn – tìm theo tên).
  - `enum Action`, xử lý trong `fn apply`
  - `file_panel` / `file_panel_body`, `panels_ui`, `toolbar`, `fkey_bar`
  - `handle_keys`, `settings_window`, các hộp thoại `enum Dialog`
  - `apply_style`
- `panel.rs`: Tab và khung (lịch sử, sắp xếp, lọc, tìm kiếm). `config.rs`: `Config`/`Theme`, đường dẫn cấu hình, chế độ portable.
- `fsutil.rs`: đọc thư mục, UNC/NAS, sao chép/di chuyển/xóa chạy nền (`spawn_job`, `run_job`, `retry_locked`).
- `preview.rs`: luồng nền đọc file; `show()` vẽ ảnh, văn bản, thư mục, file nén và thanh video.
- `archive.rs`: đọc danh mục zip/7z/rar (RAR tự đọc header). `video.rs`: phát video qua MFPlay (Windows).
- `winshell.rs`: COM của Windows: preview handler, menu chuột phải, icon, kéo ra ngoài, chọn màu. `platform.rs`: clipboard, mở chương trình.
- `themeui.rs`: trang màu kiểu Double Commander, `row_look`. `colorpick.rs`: ô chọn màu. `i18n.rs`: bảng dịch EN.

## Lệnh
- Kiểm nhanh: `cargo check -q 2>&1 | tail -40`. Chạy thử: `cargo run`.
- Trước khi commit: `cargo fmt`, `cargo clippy -q -- -D warnings`, `cargo test -q`. Cả ba hiện đều sạch – giữ nguyên.
- Đóng gói vào `dist\`: `.\build.ps1`. Features: mặc định `wgpu`; `opengl`; `portable`.

## Quy ước & cạm bẫy
- **Chuỗi giao diện:**
  - Viết bằng tiếng Việt trong `tr("…")` (app.rs) hoặc `t()`/`tf("… {}", &[&x])` (file khác), rồi thêm cặp `("vi", "en")` vào bảng `EN` trong `i18n.rs`.
  - Test `all_strings_translated` sẽ báo chuỗi thiếu bản dịch.
  - Nếu thêm file .rs mới có chuỗi giao diện, thêm `include_str!` cho file đó vào test.
- **Cấu hình:**
  - `Config` dùng `#[serde(default)]`. Trường mới phải có giá trị trong `impl Default`. Không đổi tên hay xóa trường, vì cấu hình cũ của người dùng phải đọc được.
  - Khi thử, không xóa `%APPDATA%\RCommander\config.json`.
- **Code chỉ cho Windows:** viết trong `#[cfg(windows)] mod imp` và luôn kèm bản stub cho hệ khác, để `cargo test` biên dịch được mọi nơi.
  - Hàm Win32 dùng crate `windows` 0.101 (nhớ thêm feature vào Cargo.toml).
  - DLL có thể thiếu trên máy (ví dụ Media Foundation trên Windows bản N) thì nạp động bằng `LoadLibraryW`, không link tĩnh.
- **egui 0.38:**
  - Dùng `egui::Panel::top/left/...`, `App::ui`, `ui.close()`.
  - Dùng `Id::unique` (`Id::new` đã deprecated).
  - `NativeOptions.clipboard_shortcuts = false`, nên Ctrl+C/X/V tự xử lý: với ô chữ dùng `text_edit_clipboard`, với file dùng `platform`.
- **Preview handler và trình phát video giữ file mở.**
  - Mọi thao tác xóa/di chuyển/đổi tên phải gọi `release_preview()` trước. `App::start_job` đã gọi sẵn: luôn chạy tác vụ file qua hàm này, không gọi thẳng `spawn_job`.
  - Lúc job đang chạy thì không mở lại khung xem trước (`file_job_running`).
  - `start_job` bỏ qua mục đang được tác vụ khác xử lý (`Job::blocks`); đổi tên cũng là một tác vụ (`JobKind::Rename`).
  - `PreviewHost` chạy COM trong luồng riêng (`Worker`). Luồng giao diện chỉ ghi yêu cầu, không được chờ trình xem (Word bận là treo app); chỉ tác vụ nền mới chờ, qua `releaser().wait()`.
  - Thử khung xem trước thật: `cargo test preview_thread -- --ignored`.
- **Thao tác nhanh:**
  - `Action` chạy ở cuối khung hình, còn mũi tên/đánh dấu có tác dụng ngay. Sau một phím lệnh, `handle_keys` để các phím còn lại sang khung hình kế (`key_queue`), nếu không lệnh sẽ nhắm nhầm file.
  - Tác vụ xong chỉ kéo con trỏ tới file mới khi con trỏ chưa rời mục lúc bắt đầu (`Job::origin`). File đã mất được bỏ khỏi danh sách ngay (`Tab::remove_gone`).
- **Hộp đặt tên (`Dialog::Name`)** dùng chung cho F2 và Shift+F5 (`Action::CopyAs`). Kiểm tra tên trùng chạy ở luồng nền (`NameCheck`): luồng giao diện không được đọc file trong hộp này, vì phần mềm bảo mật có thể giữ lệnh đọc.
- **Không hỏi xác nhận khi sao chép/di chuyển**, chỉ hỏi khi trùng tên file (`confirm_drop` mặc định false).
- **Không thêm thư viện nặng** nếu chưa hỏi. Không commit `dist/`, `target/`.

## Kiểm thử
- Logic thuần thì viết unit test, ví dụ test `tree_and_root`, `unc_paths`, `locked_detection`.
- Kiểm tra bộ đọc RAR với file mẫu: test `rar_samples` (đang `#[ignore]`, cần biến môi trường `RAR_SAMPLES`/`RAR_EXPECTED`).
- Giao diện và code `cfg(windows)`: chạy `cargo run` rồi thử đúng tính năng vừa sửa.
- Trên máy không phải Windows, đặt `RC_FAKE_VIDEO=1` để giả lập trình phát và xem thanh điều khiển video.

## Phát hành (chỉ khi người dùng yêu cầu)
1. Nâng `version` trong `Cargo.toml` và cập nhật README nếu có tính năng mới.
2. Viết `.github/release-notes/v<ver>.md`: ngắn, nêu điểm mới, bảng tải về (xem mẫu ở bản trước).
3. Commit, rồi `git tag v<ver>` và `git push origin main v<ver>`.
4. CI (`.github/workflows/build.yml`) build trên Windows, tạo Release lấy nội dung từ file ở bước 2, và gắn 3 file: `RCommander.exe`, `RCommander-OpenGL.exe`, `RCommander-<ver>-portable-win64.zip`.
5. Theo dõi bằng `gh run watch`.

## Tiến độ bàn giao hiện tại
- Bản phát hành mới nhất: v0.7.12 (Shift+F5 và nút ở thanh dưới: sao chép kèm đặt tên, phím F5 vẫn chép ngay; kiểm tra tên trùng chạy nền), chưa có kết quả thử của người dùng.
- Bản v0.7.11 (nút 👁 Xem nội dung / Ctrl+Shift+Q trong khung xem trước, `Config::preview_files`; đổi tên trùng thì cho chọn tên khác hoặc ghi đè). Người dùng đã thử, ổn. Khi người dùng báo tính năng mới không chạy, xem phiên bản exe đang dùng trước: ngày 24/12/2026 máy vẫn chạy 0.7.7. Bản v0.7.8 người dùng đã thử, ổn.
- **Người dùng đã thử trên Windows (23/12/2026), kết quả khả quan:** kéo thả tab, thanh cuộn/vạch đánh dấu khung, xem trước 7z/rar, chế độ ▶ khi tắt tự phát, chặn tác vụ trùng. Video phát được.
- **App tự đóng khi xóa/di chuyển/đổi tên nhanh; file thành chữ thường và không biến mất:** nhiều khả năng do phần mềm bảo mật giám sát hành vi (Trend Micro), không phải do khung xem trước.
  - Dấu hiệu: thoát với code 0, không có `crash.log`; xem (chỉ đọc) `…\Trend Micro\Client Server Security Agent\Misc\AEGIS_BM.log`.
  - Cách xử lý: xin người quản trị thêm ngoại lệ, về lâu dài ký số exe. Không sửa app để né. Không chạy thử di chuyển file hàng loạt trên máy có phần mềm này.
- **Treo khi đổi tên (0.7.6, 23/12/2026):** Event Log ghi `AppHangXProcB1`, chờ WINWORD.EXE. Đã chuyển khung xem trước và đổi tên khỏi luồng giao diện, phát hành ở v0.7.7, chưa có kết quả thử với file Word thật. Lần treo 14:16:40 cùng ngày lại trùng giây với một mục Trend Micro.
- **Lỗi khi thao tác nhanh (23/12/2026):** đã sửa phần của app (xem mục Thao tác nhanh), phát hành ở v0.7.9, chưa có kết quả thử của người dùng. Từ v0.7.7 không còn mục treo trong Event Log, nhưng log Trend Micro vẫn có mục về RCommander (14:35–14:45, 16:02, 16:42).
- **Trend Micro và quy trình của người dùng (25/12/2026, v0.7.11):** F6 cặp Word+PDF từ `WAKOT12` sang `MSDS\WAKO` → F5 bản PDF sang thư mục lô hàng → đổi tên thêm số thứ tự; app bị tắt quanh bước đổi tên. Cần ngoại lệ giám sát hành vi. Đã thêm Shift+F5 cho tiện quy trình này, phát hành ở v0.7.12.
- **Crash 10:01 ngày 25/12/2026:** panic egui-wgpu "Failed to create staging buffer", chưa sửa; tạm dùng bản OpenGL.
- **Chưa rõ nguyên nhân:** 3 lần crash `0xc0000409` ở 0.7.1/0.7.3 (16–18/12/2026). Nếu lặp lại, xem `crash.log`.
- **Ý tưởng đã đề xuất, chưa làm:** kéo tab sang khung kia.
- **Giới hạn đã biết:**
  - Tên trong file zip không theo chuẩn UTF‑8 được đọc theo CP437, nên có thể lỗi dấu.
  - Liên kết thư mục (link/junction) trong RAR được coi là thư mục.
  - Định dạng video phát được tùy codec trên máy.
