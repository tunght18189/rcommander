# RCommander

Trình quản lý file 2 khung cho Windows, viết bằng Rust. Có các tính năng cơ bản của Double Commander và bố cục chia khung giống Directory Opus. Giao diện có **tiếng Việt và tiếng Anh**.

*A dual-pane file manager for Windows written in Rust: Double Commander basics with a Directory Opus-style layout. English section below.*

```
┌──────────┬─────────────────┬──────────────────┐
│          │  Khung file 1   │                  │
│  Cây     │  (tab, ổ đĩa)   │                  │
│  thư mục ├─────────────────┤    Xem trước     │
│          │  Khung file 2   │  (cao hết màn)   │
│          │  (tab, ổ đĩa)   │                  │
└──────────┴─────────────────┴──────────────────┘
```

## Tải về và chạy

Có hai bản, cả hai đều không cần cài đặt và không cần DLL đi kèm (Windows 10/11 64‑bit):

| Bản | File | Cấu hình lưu ở đâu |
|---|---|---|
| **Thường** | `RCommander.exe` | `%APPDATA%\RCommander\config.json` |
| **Portable** | `RCommander-<phiên bản>-portable-win64.zip` | `config.json` cạnh file .exe. Chép cả thư mục vào USB là mang đi được |

Nếu `RCommander.exe` không mở được, thường gặp ở máy cũ, máy ảo hoặc khi dùng qua Remote Desktop, hãy dùng **`RCommander-OpenGL.exe`**. Đây là cùng một chương trình, chỉ khác cách vẽ giao diện. Bản portable cũng có sẵn cả hai file này.

**Ghim lên taskbar:** từ bản 0.6.1, file .exe có icon riêng. Nếu trước đó bạn đã ghim bản cũ (icon trống), hãy bỏ ghim (Unpin from taskbar) rồi chạy bản mới và ghim lại.

**Cập nhật bản portable:** giải nén bản mới rồi chép đè vào thư mục cũ. File `config.json` (cài đặt của bạn) không có trong gói `.zip` nên không bị ghi đè. Các tùy chọn mới tự nhận giá trị mặc định, các thiết lập cũ vẫn giữ nguyên. Với bản thường cũng vậy: chỉ cần thay file `.exe`.

Bạn cũng có thể biến bản thường thành portable: tạo một file tên `portable` (không có đuôi) đặt cạnh `RCommander.exe`.

**Ngôn ngữ:** vào menu *Hiển thị › 🌐 Ngôn ngữ / Language*, hoặc *Cấu hình › Cài đặt › Chung*. Có 3 lựa chọn: Tự động (theo ngôn ngữ của Windows), Tiếng Việt, English. Giao diện đổi ngay, không cần khởi động lại.

## Tính năng

**Bố cục**
- Cây thư mục bên trái, tự mở theo thư mục đang xem (có thể tắt).
- Hai khung file xếp trên dưới. Kéo thanh ngăn giữa để đổi tỉ lệ, double‑click thanh ngăn để về 50/50.
- Khung xem trước bên phải, cao hết màn hình. Nó luôn hiện file đang chọn ở khung đang hoạt động, dù là khung trên hay khung dưới.
  Bật/tắt bằng nút **👁 Xem trước** trên thanh công cụ hoặc **Ctrl+Q**. Cây thư mục bật/tắt bằng nút **🌲 Cây** hoặc **F9**.
- Nút **👁 Xem nội dung** ở góc trên bên phải khung xem trước, hoặc **Ctrl+Shift+Q**: tắt thì khung vẫn ở chỗ cũ nhưng chỉ hiện thông tin file (loại, kích thước, ngày sửa, ngày tạo…) và không mở file. Thư mục và file nén (zip, 7z, rar) vẫn được liệt kê như thường, F3 vẫn xem được nội dung.
- **Đánh dấu khung đang dùng** (Cài đặt → Chung): vạch màu phía trên (mặc định), vạch màu bên trái, viền quanh khung, hoặc chỉ tô thanh đường dẫn. Chỉnh độ dày (1–10px) và màu ngay ở đó.
- **Thanh cuộn danh sách file** luôn hiện, hình chữ nhật, dễ thấy đang ở đâu khi lăn chuột. Trong Cài đặt → Chung có thể đổi độ rộng (2–20px), chọn màu riêng, hoặc chỉ hiện khi rê chuột.
- **Kéo thả tab** để đổi thứ tự: vạch màu chỉ chỗ sẽ thả; kéo ra ngoài thanh tab rồi thả để hủy.
- **Chế độ 1 khung**: nút **▭ 1 khung** trên thanh công cụ, menu Hiển thị hoặc **Ctrl+F9**. Khi bật, chỉ hiện khung đang dùng và kéo dài từ trên xuống dưới; khung xem trước và cây thư mục giữ nguyên chỗ cũ.
  Khung đang ẩn được giữ nguyên, không lệnh nào tác động tới nó cho đến khi bật lại 2 khung: F5/F6 mở hộp thoại để nhập nơi đến; Tab, Ctrl+U, Ctrl+=, Ctrl+O tạm không dùng.
- **PDF, Word, Excel, PowerPoint, email Outlook…** được xem bằng chính trình xem trước của Windows (giống khung Preview của File Explorer).
  Các trình xem này do phần mềm đã cài trên máy cung cấp: Office cho file Office; Edge, Adobe Reader hoặc Foxit cho PDF.
  Nếu loại file nào Explorer xem được thì RCommander cũng xem được. Có thể tắt trong Cài đặt › Chung.
- Video và các file có ảnh thu nhỏ (thumbnail) của Windows sẽ hiện ảnh thu nhỏ.
- **Xem trước file nén (.zip, .7z, .rar)**: hiện cây thư mục bên trong (không cần giải nén), số file, dung lượng khi giải nén. Cho biết mọi thứ có nằm gọn trong **một thư mục chung** không: nếu có thì giải nén ngay tại chỗ (Extract here) được, nếu không thì nên giải nén vào thư mục mới. Báo file có mật khẩu. RAR chia nhiều phần (`.part1.rar`, `.r00`) được đọc gộp.
- **Phát video và nhạc ngay trong khung xem trước** (mp4, mkv, mov, wmv, avi, webm, mp3, flac, m4a…), dùng Media Foundation có sẵn của Windows: nút phát/tạm dừng (hoặc bấm vào video), thanh tua, tắt tiếng, âm lượng. Bỏ ô **Tự phát** (ngay trên thanh điều khiển, hoặc trong Cài đặt › Chung) để chỉ phát khi bấm ▶: lúc chưa phát khung hiện ảnh thu nhỏ và không mở file. Tắt hẳn phát video trong Cài đặt › Chung. Định dạng nào phát được phụ thuộc codec trên máy (giống app Phim & TV); không phát được thì hiện ảnh thu nhỏ như cũ.
- **Xem ảnh**: lăn chuột để phóng to / thu nhỏ quanh con trỏ, kéo để di chuyển, bấm đúp để chuyển vừa khung ↔ 100%. Ảnh GIF động được chạy.
- **Xem trước thư mục**: hiện danh sách thư mục con và file bên trong. **Bấm vào thư mục con để mở luôn** trong khung đang dùng; bấm vào file để chuyển tới và chọn file đó.
- Chương trình tự xem: ảnh (png, jpg, gif, bmp, webp, ico, tiff), văn bản (UTF‑8, UTF‑16, ANSI), file nhị phân dạng hex, và nội dung thư mục. F3 mở phần xem trước trong cửa sổ lớn.
- **Icon file lấy theo ứng dụng mặc định của Windows** (file .exe hiện icon riêng của nó).

**Tab**
- Nhiều tab cho mỗi khung (Ctrl+T, Ctrl+W, Ctrl+Tab). **Tab xuống nhiều dòng** khi mở nhiều tab. Có thể chuyển sang một dòng cuộn ngang trong menu Hiển thị.
- **Đổi màu tab**: chuột phải vào tab rồi chọn một màu có sẵn, hoặc "Màu khác" để tự chọn.
- Khóa tab, đổi tên tab, nhân bản tab, đóng các tab khác. Bấm chuột giữa để đóng tab.
- **Ghi nhớ trạng thái tab**: khi mở lại chương trình, mỗi tab giữ nguyên thư mục, cách sắp xếp (tên / đuôi / kích thước / ngày, tăng hay giảm), file đang chọn, lịch sử Lùi/Tiến, màu, tên và trạng thái khóa.
- **Mở lại tab vừa đóng**: Ctrl+Shift+T, nhớ 20 tab gần nhất.

**Màu sắc** (Cấu hình › Cài đặt › Màu sắc), giống trang "Colors › File panels" của Double Commander
- Mỗi màu chọn từ danh sách gồm **màu hệ thống Windows** (Window Text, Window, Highlight, Button Face, Inactive Caption…) và các màu cơ bản (Red, Maroon, Navy, Orange…), hoặc bấm ô màu bên cạnh để chọn màu tùy ý (bảng màu, hex, bánh xe màu, hộp thoại màu của Windows).
  Màu gắn với màu hệ thống sẽ tự đổi theo cài đặt Windows.
- Các màu: chữ, chữ thư mục, nền, nền 2 (dòng xen kẽ), màu đánh dấu, màu đánh dấu trên thanh chọn, màu thanh chọn, chữ trên thanh chọn,
  thanh chọn và màu đánh dấu ở khung không dùng, viền thanh chọn, tiêu đề cột, viền khung đang dùng, thanh đường dẫn (khung đang dùng / khung kia).
- Tùy chọn: đảo màu mục đánh dấu (Use Inverted Selection), tô thanh chọn ở khung không dùng (Use Inactive Sel Color), thanh chọn dạng khung viền (Use Frame Cursor),
  giữ màu theo đuôi file trên thanh chọn (Allow Overcolor), độ sáng khung không dùng, nút **Về mặc định Double Commander**.
- **Xem trước trực tiếp** hai khung (đang dùng / không dùng) ngay trong trang cài đặt: bấm để di chuyển thanh chọn, Ctrl+bấm để đánh dấu.
- Mẫu có sẵn: Windows (màu hệ thống), Sáng, Tối, Double Commander, Directory Opus, Norton / Far.

**Tô màu (highlight)**
- **Tô màu nền file/thư mục**: chuột phải › Tô màu đánh dấu, hoặc phím Ctrl+1 … Ctrl+8. Ctrl+0 để bỏ.
- **Màu chữ theo đuôi file** (file nén, chương trình, ảnh, tài liệu…), sửa được trong Cài đặt.

**Truy cập nhanh**
- **Kéo thả file .exe, shortcut (.lnk) hoặc thư mục từ Explorer lên thanh công cụ** để thêm nút, giống Double Commander. Cũng có thể dùng nút **＋**.
- **Chọn file rồi bấm nút ứng dụng**: các file đang chọn được mở bằng ứng dụng đó. Bạn cũng có thể **kéo file từ khung thả vào nút ứng dụng**.
  Mỗi nút ứng dụng có 2 chế độ, đổi bằng **chuột phải vào nút › Khi bấm nút**:
  - **Mở file đang chọn bằng ứng dụng này** (mặc định): chọn file Word, Excel, PDF… rồi bấm nút là file mở bằng ứng dụng đó. Nếu đang chọn thư mục hoặc chưa chọn file nào, ứng dụng chỉ chạy như bình thường.
  - **Chỉ chạy ứng dụng**: bấm nút là chạy ứng dụng, không mở kèm file nào.
  Cũng đổi được trong Cài đặt › Thanh truy cập nhanh, cột "Mở file đang chọn". Kéo file thả vào nút luôn mở file bằng ứng dụng đó, ở cả hai chế độ.
- Tham số nâng cao: `%s` là các file đang chọn, `%f` là file dưới con trỏ, `%d` là thư mục hiện tại.
- **Icon riêng cho từng nút**: chuột phải vào nút › Icon. Chọn từ file `.ico`, `.png`, `.exe`, `.dll`, hoặc chọn một emoji. Cũng chỉnh được ở cột Icon trong Cài đặt › Thanh truy cập nhanh.
- Menu **Mở bằng…** khi chuột phải vào file, có thể lọc theo đuôi file.
- **Yêu thích**: Ctrl+D để thêm, nút ★ trên mỗi khung để mở nhanh.

**Thao tác file**
- F5 sao chép, F6 di chuyển (chạy nền, có tiến trình và nút Hủy), F7 tạo thư mục, F2 đổi tên, F8/Del xóa vào Thùng rác, Shift+Del xóa vĩnh viễn.
- **Shift+F5 sao chép với tên mới**: chép một file hoặc thư mục sang khung kia và đặt tên ngay. Ô tên hiện sẵn tên cũ, con trỏ ở đầu để tiện thêm số thứ tự như `59. `; giữ nguyên tên thì bấm OK. Nút sao chép ở thanh dưới dùng lệnh này; phím F5 vẫn chép ngay, không hỏi. Khi chọn nhiều mục, hoặc ở chế độ 1 khung, Shift+F5 làm như F5.
- Đổi tên trùng với mục đã có: hộp thoại giữ nguyên để gõ tên khác, dùng tên gợi ý dạng `tên (1)`, hoặc ghi đè (chỉ file lên file).
- **Kéo thả**: kéo file sang khung kia hoặc vào một thư mục để sao chép (giữ Shift để di chuyển). Thả file từ Explorer vào khung để sao chép vào đó.
- **Không hỏi xác nhận khi sao chép / di chuyển**: F5, F6, Ctrl+V, kéo thả giữa hai khung, kéo từ Explorer vào, thả lên nút thư mục, và lệnh "Sao chép / Di chuyển sang khung kia" trong menu chuột phải đều chép ngay.
  Chỉ khi ở đích đã có file trùng tên mới hiện bảng chọn Ghi đè / Bỏ qua file trùng / Tự đổi tên / Hủy.
  File đang được một tác vụ khác xử lý thì được bỏ qua, có báo ở thanh trạng thái.
  Dán (Ctrl+V) vào chính thư mục chứa file thì tạo bản sao `tên (1).đuôi`, giống Explorer.
  Muốn luôn được hỏi trước: bật "Hỏi xác nhận khi sao chép / di chuyển" trong Cài đặt › Chung. Khi hai khung cùng một thư mục, F5/F6 vẫn mở hộp thoại để bạn đặt tên mới.
- **Kéo file ra ngoài cửa sổ**: kéo từ RCommander sang Explorer, Desktop, Zalo, Outlook, trình duyệt… để sao chép, di chuyển hoặc đính kèm. Kéo giữa hai cửa sổ RCommander cũng được.
- **Menu chuột phải của Windows**: có đủ các mục giống Explorer (NanaZip/7‑Zip, OneDrive, PDF‑XChange, Send to, Open with…). RCommander chèn thêm các mục riêng lên đầu menu:
  mở bằng ứng dụng đã cấu hình hoặc ứng dụng trên thanh công cụ, tô màu, sao chép/di chuyển sang khung kia, chép đường dẫn.
  Shift+chuột phải hiện thêm lệnh mở rộng (giống Explorer). Shift+F10 mở menu bằng bàn phím. Có thể tắt trong Cài đặt › Chung để dùng menu riêng của RCommander.
- **Chuột phải vào chỗ trống** trong thư mục (hoặc vào dòng `..`, hoặc Shift+F10 khi con trỏ ở `..`) mở **menu thư mục** giống Explorer: New ▸ (tạo file/thư mục mới), Paste, Open in Terminal, Properties và các mục do phần mềm khác thêm vào.
  Phía trên menu có các mục của RCommander: Làm mới, Dán, Tạo thư mục, Mở CMD, Sắp xếp theo ▸, Thêm vào Yêu thích, Chép đường dẫn, Thuộc tính thư mục.
- **Dán file từ Remote Desktop**: Ctrl+V hoặc "Dán" nhận được cả file chép từ Remote Desktop và các "file ảo" khác. Trường hợp này RCommander dùng chính lệnh Paste của Windows.
- Ctrl+C / Ctrl+X / Ctrl+V dùng chung clipboard với Windows Explorer. Alt+Enter mở Properties.
- **Lọc khi gõ**: đang ở trong thư mục mà gõ chữ thì danh sách chỉ còn các mục có chứa chuỗi đó. Ô lọc hiện ở thanh trạng thái phía dưới khung, kèm số mục khớp.
  Backspace xóa bớt ký tự (xóa hết rồi mà còn bấm dồn thì không bị nhảy ra thư mục cha; ngừng khoảng 1,5 giây rồi bấm lại mới lên), Esc hoặc nút ✖ để bỏ lọc. Dùng được ký tự đại diện (`*.pdf`) và nhiều mẫu cách nhau bởi `;` (`*.doc*;*.xls*`). Ctrl+F mở ô lọc.
- **Xem phiên bản**: menu Trợ giúp hiện số phiên bản; bấm vào để xem loại bản, nơi đặt chương trình và file cấu hình.
- **Tìm kiếm**: ô tìm kiếm riêng trên thanh công cụ. Bấm vào ô hoặc nhấn Alt+F7 / Ctrl+Shift+F, gõ rồi nhấn Enter.
  Chương trình tìm theo tên trong thư mục hiện tại và mọi thư mục con, chạy nền. Kết quả hiện trong một tab 🔍 riêng.
  Trong tab kết quả: Enter mở file, Ctrl+Enter tới thư mục chứa file, Backspace thoát về thư mục.
- **Chọn nhiều file**: Ctrl+bấm, Shift+bấm, Insert, Space hoặc Shift+↑↓. Các file được chọn bôi đỏ. Bấm chuột thường (không giữ Ctrl/Shift) vào một file khác thì bỏ chọn cả nhóm, giống Explorer. Bấm vào chính một file trong nhóm thì nhóm vẫn giữ nguyên để kéo thả. Có thể tắt trong Cài đặt › Chung.
- **Sao chép hoặc kéo thả xong**: con trỏ ở khung đích tự đặt vào file vừa chép; chép nhiều file thì cả nhóm được đánh dấu.
- **Thanh địa chỉ dạng từng đoạn**: `H: › OneDrive › GKFV › 2026`. Bấm vào đoạn nào thì chuyển tới thư mục đó. Bấm vào chỗ trống trên thanh (hoặc Ctrl+L) để gõ địa chỉ mới, kể cả `\\server\share`.
- **Kéo đổi độ rộng cột** Tên / Đuôi / Kích thước / Ngày ở ranh giới tiêu đề cột. Bấm đúp vào ranh giới để về mặc định.
- **Bấm vào chỗ trống** bên dưới danh sách để lên thư mục cha, giống Double Commander. Chọn Bấm đúp (mặc định), Bấm một lần hoặc Tắt trong Cài đặt › Chung.
- Space trên thư mục để tính dung lượng.
- Danh sách tự làm mới khi thư mục thay đổi. Đọc ổ mạng `\\server\share` ở luồng nền nên không làm treo giao diện.
- **Ổ mạng / NAS**: gõ `\\192.168.33.2` (chỉ tên máy chủ) để xem danh sách thư mục chia sẻ, giống Explorer. Từ một thư mục chia sẻ, nhấn `..` / Backspace hoặc bấm đoạn `\\192.168.33.2` trên thanh địa chỉ để quay lại danh sách đó.

Xem toàn bộ phím tắt trong menu **Trợ giúp › Phím tắt**.

## Build từ mã nguồn

Cài Rust từ https://rustup.rs, rồi mở PowerShell tại thư mục mã nguồn:

```powershell
.\build.ps1                  # build tất cả: bản thường + bản portable
.\build.ps1 -Only standard   # chỉ RCommander.exe và RCommander-OpenGL.exe
.\build.ps1 -Only portable   # chỉ file .zip portable
```

Kết quả nằm trong thư mục `dist\`. Nếu PowerShell chặn script, chạy:
`powershell -ExecutionPolicy Bypass -File .\build.ps1`

Hoặc build bằng lệnh cargo:

| Lệnh | Kết quả |
|---|---|
| `cargo build --release` | Bản thường |
| `cargo build --release --no-default-features --features opengl` | Bản OpenGL |
| `cargo build --release --features portable` | Bản portable |

**GitHub Actions:** mỗi lần đẩy code lên `main`, GitHub tự build và lưu các file ở mục *Actions › Artifacts*. Đẩy một tag dạng `v0.1.0` (`git tag v0.1.0 && git push origin v0.1.0`) để tự tạo bản **Release** kèm file .exe và .zip portable.

## Cấu trúc mã nguồn

| File | Nội dung |
|---|---|
| `src/main.rs` | Khởi động cửa sổ |
| `src/app.rs` | Giao diện: menu, thanh công cụ, cây thư mục, 2 khung file, hộp thoại, cài đặt, phím tắt |
| `src/panel.rs` | Dữ liệu tab/khung: lịch sử, sắp xếp, lọc, đánh dấu, cuộn |
| `src/fsutil.rs` | Đọc thư mục, ổ đĩa, sao chép/di chuyển/xóa chạy nền |
| `src/preview.rs` | Khung xem trước (luồng nền đọc file) |
| `src/platform.rs` | Tích hợp Windows: clipboard file, Properties, chạy chương trình, font |
| `src/config.rs` | Cấu hình JSON, chế độ portable, bảng màu |
| `resources/` | Icon (`rcommander.ico`, `icon-256.png`, script vẽ `make_icon.py`), manifest Windows; `build.rs` nhúng chúng vào .exe |
| `src/i18n.rs` | Bảng dịch tiếng Anh. Thêm chuỗi mới: viết `tr("…")` trong mã rồi thêm một dòng vào bảng `EN` |

Giao diện dùng thư viện [egui](https://github.com/emilk/egui) (bản 0.38).

**Phát triển với Claude Code (VS Code):**
- Mở thư mục repo trong VS Code. Claude Code tự đọc `CLAUDE.md` (bản đồ mã, quy ước, cách phát hành) và `.claude/settings.json` (lệnh được phép chạy, lệnh cần hỏi, file không đọc).
- Phát hành: nâng version, viết `.github/release-notes/v<ver>.md`, rồi đẩy tag `v<ver>`. CI tự build và tạo bản phát hành.

---

## English

**Download:** `RCommander.exe` (settings stored in `%APPDATA%\RCommander`) or the **portable** zip (settings stored next to the .exe). If the app does not start, which can happen on old GPUs, VMs or Remote Desktop, use `RCommander-OpenGL.exe`. To make the regular build portable, create an empty file named `portable` next to it.

**Language:** *View › 🌐 Ngôn ngữ / Language*, or *Settings › Options… › General*. The choices are Auto (follows Windows), Tiếng Việt, and English. The change applies immediately.

**Layout:** a folder tree on the left (F9), two file panels stacked vertically, and a full-height preview pane on the right (Ctrl+Q). The preview follows the selected file in whichever panel is active. PDF and Office files are shown with Windows' own preview handlers, the same ones File Explorer uses. File icons come from the default Windows applications.

**Drag & context menu:** drag files out to Explorer, the Desktop or any app. Right-click shows the full Windows Explorer context menu, with RCommander's own items added on top: open with configured or toolbar apps, highlight, copy or move to the other panel, copy path. Shift+F10 opens it from the keyboard.

**Toolbar:** drag an .exe, .lnk or folder from Explorer onto the toolbar to add a button. Select files and click an app button to open them with that app, or drag files from a panel onto the button.

**Features:**
- Tabs with custom colors, locking and renaming.
- File and folder highlight colors (Ctrl+1…8, Ctrl+0 to clear).
- Text colors by file extension.
- Quick-access toolbar for folders and apps.
- *Open with…* menu.
- Favorites (Ctrl+D).
- Background copy and move with progress (F5/F6).
- Shift+F5 copies one item to the other panel with a new name.
- F7 new folder, F2 rename, F8 delete to Recycle Bin.
- Ctrl+C/X/V shared with Explorer.
- Quick search, filter (Ctrl+F), folder size (Space).
- Auto-refresh; network shares are read in the background.

See *Help › Keyboard shortcuts* for the full list.

**Build:** install Rust, then run `.\build.ps1`. Output goes to `dist\`. Pushing a `v*` tag makes GitHub Actions publish a Release with all binaries.
