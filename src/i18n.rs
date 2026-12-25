//! Đa ngôn ngữ: tiếng Việt (gốc) và tiếng Anh.
//! Chuỗi trong mã nguồn viết bằng tiếng Việt; `t()` trả về bản dịch theo ngôn ngữ đang chọn.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set_english(en: bool) {
    ENGLISH.store(en, Ordering::Relaxed);
}

pub fn is_english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// Ngôn ngữ giao diện của hệ điều hành có phải tiếng Việt không
pub fn system_is_vietnamese() -> bool {
    #[cfg(windows)]
    {
        let id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        id & 0x3FF == 0x2A
    }
    #[cfg(not(windows))]
    {
        std::env::var("LANG").map(|l| l.starts_with("vi")).unwrap_or(false)
    }
}

/// Áp dụng cài đặt ngôn ngữ: "vi", "en" hoặc "auto"
pub fn apply(setting: &str) {
    set_english(match setting {
        "en" => true,
        "vi" => false,
        _ => !system_is_vietnamese(),
    });
}

fn table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| EN.iter().copied().collect())
}

/// Dịch một chuỗi
pub fn t(vi: &'static str) -> &'static str {
    if !is_english() {
        return vi;
    }
    table().get(vi).copied().unwrap_or(vi)
}

/// Dịch một mẫu có chỗ trống `{}` rồi điền tham số theo thứ tự
pub fn tf(vi: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    let tpl = t(vi);
    let mut out = String::with_capacity(tpl.len() + 16);
    let mut it = args.iter();
    let mut rest = tpl;
    while let Some(i) = rest.find("{}") {
        out.push_str(&rest[..i]);
        if let Some(a) = it.next() {
            out.push_str(&a.to_string());
        }
        rest = &rest[i + 2..];
    }
    out.push_str(rest);
    out
}

const EN: &[(&str, &str)] = &[
    ("Tạo thư mục", "New folder"),
    ("Đổi tên", "Rename"),
    ("Sao chép", "Copy"),
    ("Di chuyển", "Move"),
    ("Xóa vào Thùng rác", "Delete to Recycle Bin"),
    ("Xóa vĩnh viễn", "Delete permanently"),
    ("Thuộc tính", "Properties"),
    ("Chọn tất cả", "Select all"),
    ("Bỏ chọn tất cả", "Deselect all"),
    ("Đảo chọn", "Invert selection"),
    ("Lọc theo tên", "Filter by name"),
    ("Tab mới", "New tab"),
    ("Đóng tab", "Close tab"),
    ("★ Thêm thư mục hiện tại", "★ Add current folder"),
    ("Đổi chỗ 2 khung", "Swap panels"),
    ("Khung kia = khung này", "Other panel = this panel"),
    ("Làm mới", "Refresh"),
    ("Bỏ tô màu", "Remove highlight"),
    ("Mở ở khung kia", "Open in other panel"),
    ("Chép", "Copy"),
    ("Cắt", "Cut"),
    ("Dán", "Paste"),
    ("Chép đường dẫn", "Copy path"),
    ("Xóa", "Delete"),
    ("Không lưu được cấu hình: {}", "Could not save settings: {}"),
    ("Không mở được: {}", "Could not open: {}"),
    ("Đã {} {} mục vào clipboard", "{} {} item(s) to clipboard"),
    ("Đã thêm vào Yêu thích: {}", "Added to Favorites: {}"),
    ("Không mở được CMD: {}", "Could not open CMD: {}"),
    ("Không chạy được {}: {}", "Could not run {}: {}"),
    ("Tác vụ vừa xong có {} lỗi/cảnh báo", "Last operation finished with {} error(s)/warning(s)"),
    ("{} trống / {}", "{} free / {}"),
    ("Lỗi: {}", "Error: {}"),
    ("Đã chọn {} / {} mục ({} / {}) • {} thư mục, {} file", "Selected {} / {} item(s) ({} / {}) • {} folder(s), {} file(s)"),
    ("{} \"{}\" tới:", "{} \"{}\" to:"),
    ("{} {} mục tới:", "{} {} item(s) to:"),
    ("Không tạo được thư mục: {}", "Could not create folder: {}"),
    ("Đổi tên → {}", "Rename → {}"),
    ("đã có mục tên \"{}\"", "an item named \"{}\" already exists"),
    ("Không đổi tên được: {}", "Could not rename: {}"),
    ("Xóa \"{}\"?", "Delete \"{}\"?"),
    ("Xóa {} mục đã chọn?", "Delete {} selected item(s)?"),
    ("File cấu hình: {}", "Settings file: {}"),
    ("Tab đang khóa – mở khóa trước khi đóng", "Tab is locked – unlock it before closing"),
    ("Đã chép đường dẫn vào clipboard", "Path copied to clipboard"),
    ("cắt", "Cut"),
    ("chép", "Copied"),
    ("Thư mục mới", "New folder"),
    ("Tệp", "File"),
    ("Mở CMD tại đây", "Open CMD here"),
    ("Thoát", "Exit"),
    ("Đánh dấu", "Mark"),
    ("Tô màu đánh dấu", "Highlight color"),
    ("Đổi tên tab…", "Rename tab…"),
    ("Khóa tab", "Lock tab"),
    ("Màu tab", "Tab color"),
    ("Yêu thích", "Favorites"),
    ("Hiển thị", "View"),
    ("Hiện file ẩn  (Ctrl+H)", "Show hidden files  (Ctrl+H)"),
    ("Cây thư mục", "Folder tree"),
    ("Cây tự theo thư mục hiện tại", "Tree follows current folder"),
    ("Giao diện tối", "Dark theme"),
    ("Cấu hình", "Settings"),
    ("Cài đặt…", "Options…"),
    ("Mở thư mục cấu hình", "Open settings folder"),
    ("Trợ giúp", "Help"),
    ("Phím tắt", "Keyboard shortcuts"),
    ("Phiên bản {}", "Version {}"),
    ("Chương trình: {}", "Program: {}"),
    ("Cấu hình: {}", "Settings: {}"),
    ("Xem các bản phát hành", "View releases"),
    ("◀ Sang trái", "◀ Move left"),
    ("▶ Sang phải", "▶ Move right"),
    ("Sửa…", "Edit…"),
    ("Xóa khỏi thanh", "Remove from toolbar"),
    ("📁 Thêm thư mục hiện tại", "📁 Add current folder"),
    ("▶ Thêm ứng dụng…", "▶ Add application…"),
    ("Sửa thanh công cụ…", "Edit toolbar…"),
    ("Hủy", "Cancel"),
    ("Xem", "View"),
    ("Bỏ qua", "Skip"),
    ("F2 Đổi tên", "F2 Rename"),
    ("F3 Xem", "F3 View"),
    ("F4 Sửa", "F4 Edit"),
    ("Shift+F5 Sao chép", "Shift+F5 Copy"),
    ("F6 Di chuyển", "F6 Move"),
    ("F7 Thư mục mới", "F7 New folder"),
    ("F8 Xóa", "F8 Delete"),
    ("Mở trong tab mới", "Open in new tab"),
    ("Mở trong Explorer", "Open in Explorer"),
    ("★ Thêm thư mục này", "★ Add this folder"),
    ("Nhân bản tab", "Duplicate tab"),
    ("Đóng các tab khác", "Close other tabs"),
    ("Lọc:", "Filter:"),
    ("Tên", "Name"),
    ("Đuôi", "Ext"),
    ("Kích thước", "Size"),
    ("Ngày sửa", "Modified"),
    ("Nếu đã tồn tại:", "If target exists:"),
    ("Ghi đè", "Overwrite"),
    ("Tự đổi tên", "Auto-rename"),
    ("Tạo thư mục mới", "Create new folder"),
    ("Có thể nhập đường dẫn nhiều cấp, ví dụ: a\\b\\c", "You can enter nested paths, e.g. a\\b\\c"),
    ("Tạo", "Create"),
    ("Xóa vĩnh viễn (không vào Thùng rác)", "Delete permanently (skip Recycle Bin)"),
    ("  Xóa  ", "  Delete  "),
    ("Đổi tên tab", "Rename tab"),
    ("Để trống để dùng tên thư mục", "Leave empty to use the folder name"),
    ("Thông báo", "Message"),
    ("Đóng", "Close"),
    ("Cài đặt", "Settings"),
    ("Chung", "General"),
    ("Thanh truy cập nhanh", "Quick access toolbar"),
    ("Mở bằng…", "Open with…"),
    ("Màu theo đuôi file", "Colors by extension"),
    ("File đã tô màu", "Highlighted files"),
    ("Hiện file ẩn / hệ thống", "Show hidden / system files"),
    ("Hỏi lại trước khi xóa", "Confirm before deleting"),
    ("Cây thư mục tự theo thư mục hiện tại", "Folder tree follows current folder"),
    ("Cỡ chữ:", "Font size:"),
    ("Trình soạn thảo (F4):", "Editor (F4):"),
    ("Đang chạy bản portable: cấu hình lưu cạnh file .exe.", "Running in portable mode: settings are stored next to the .exe."),
    (
        "Mẹo: tạo một file tên \"portable\" (không đuôi) cạnh RCommander.exe để chạy kiểu portable.",
        "Tip: create a file named \"portable\" (no extension) next to RCommander.exe to run in portable mode.",
    ),
    (
        "Loại Thư mục: bấm để mở trong khung đang chọn. Loại Ứng dụng: chạy chương trình.",
        "Folder type: click to open in the active panel. Application type: runs the program.",
    ),
    (
        "Tham số: %f = file dưới con trỏ, %s = các file đánh dấu, %d = thư mục hiện tại.",
        "Arguments: %f = file under cursor, %s = marked files, %d = current folder.",
    ),
    ("+ Thư mục", "+ Folder"),
    ("Thư mục", "Folder"),
    ("+ Ứng dụng", "+ Application"),
    ("Ứng dụng", "Application"),
    ("Thư mục yêu thích (Ctrl+D)", "Favorite folders (Ctrl+D)"),
    (
        "Các ứng dụng hiện trong menu chuột phải › Mở bằng. Đuôi file để trống = mọi file.",
        "Applications shown in right-click › Open with. Empty extensions = all files.",
    ),
    ("Chương trình", "Program"),
    ("Tham số", "Arguments"),
    ("Đuôi file (vd: jpg,png)", "Extensions (e.g. jpg,png)"),
    ("+ Thêm ứng dụng", "+ Add application"),
    ("Tô màu chữ theo loại file trong danh sách.", "Text color by file type in the file list."),
    ("+ Thêm quy tắc", "+ Add rule"),
    ("Mới", "New"),
    (
        "Các file/thư mục bạn đã tô màu (chuột phải › Tô màu, hoặc Ctrl+1…8, Ctrl+0 để bỏ).",
        "Files/folders you highlighted (right-click › Highlight, or Ctrl+1…8, Ctrl+0 to remove).",
    ),
    ("Xóa những mục không còn tồn tại", "Remove entries that no longer exist"),
    ("Xem (F3 / Esc để đóng)", "View (F3 / Esc to close)"),
    ("Đang xem trong cửa sổ lớn (F3)", "Viewing in large window (F3)"),
    ("Chuyển giữa khung trên / dưới", "Switch between top / bottom panel"),
    ("Mở thư mục hoặc file", "Open folder or file"),
    ("Lên thư mục cha", "Go to parent folder"),
    ("Lùi / tiến lịch sử", "Back / forward in history"),
    ("Đánh dấu (Space trên thư mục: tính dung lượng)", "Mark (Space on a folder: calculate size)"),
    ("Đánh dấu nhiều mục", "Mark multiple items"),
    ("Chọn hết / bỏ chọn / đảo chọn", "Select all / deselect / invert"),
    ("Gõ chữ", "Type letters"),
    ("Tìm nhanh theo tên", "Quick search by name"),
    ("Lọc danh sách theo tên", "Filter list by name"),
    ("Xem file trong cửa sổ lớn", "View file in large window"),
    ("Sửa bằng trình soạn thảo", "Edit with text editor"),
    ("Sao chép / di chuyển sang khung kia", "Copy / move to the other panel"),
    ("Xóa vào Thùng rác, xóa vĩnh viễn", "Delete to Recycle Bin, delete permanently"),
    ("Chép / cắt / dán file (dùng chung với Explorer)", "Copy / cut / paste files (shared with Explorer)"),
    ("Tô màu đánh dấu file, bỏ tô màu", "Highlight files, remove highlight"),
    ("Tab mới / đóng tab / tab kế", "New tab / close tab / next tab"),
    ("Thêm thư mục vào Yêu thích", "Add folder to Favorites"),
    ("Sửa đường dẫn", "Edit path"),
    ("Đổi chỗ 2 khung / khung kia = khung này", "Swap panels / other panel = this panel"),
    ("Mở thư mục dưới con trỏ ở khung kia", "Open folder under cursor in other panel"),
    ("Hiện / ẩn file ẩn", "Show / hide hidden files"),
    ("Thuộc tính (Properties)", "Properties"),
    ("Chọn chương trình", "Choose program"),
    ("Tất cả", "All files"),
    ("Màu khác", "Custom color"),
    ("Không màu", "No color"),
    ("Xóa khỏi Yêu thích", "Remove from Favorites"),
    ("Mở", "Open"),
    ("Mở (ứng dụng mặc định)", "Open (default application)"),
    ("Mở bằng", "Open with"),
    ("Sửa danh sách…", "Edit list…"),
    ("Hiện trong Explorer", "Show in Explorer"),
    ("Loại", "Type"),
    ("Đường dẫn / chương trình", "Path / program"),
    ("Không đọc được ảnh: {}", "Could not read image: {}"),
    ("{} thư mục, {} file ({})", "{} folder(s), {} file(s) ({})"),
    ("Chọn một file để xem trước", "Select a file to preview"),
    ("Vừa khung", "Fit to window"),
    ("• (chỉ hiện 512 KB đầu)", "• (only first 512 KB shown)"),
    ("Ngắt dòng", "Wrap lines"),
    ("Xem nội dung", "Show content"),
    (
        "Bật/tắt xem nội dung file (Ctrl+Shift+Q). Khi tắt chỉ hiện thông tin file; thư mục và file nén (zip, 7z, rar) vẫn được liệt kê như thường",
        "Show/hide file content (Ctrl+Shift+Q). When off, only file details are shown; folders and archives (zip, 7z, rar) are still listed as usual",
    ),
    ("Đã bật xem nội dung file", "File content preview on"),
    ("Đã tắt xem nội dung file", "File content preview off"),
    ("Bật/tắt xem nội dung file trong khung xem trước", "Show/hide file content in the preview pane"),
    ("Ngày tạo", "Created"),
    ("Chỉ đọc", "Read-only"),
    ("File nhị phân – hiển thị 16 KB đầu dạng hex", "Binary file – showing first 16 KB as hex"),
    ("Sao chép {} mục → {}", "Copy {} item(s) → {}"),
    ("Di chuyển {} mục → {}", "Move {} item(s) → {}"),
    ("Xóa vào Thùng rác {} mục", "Delete {} item(s) to Recycle Bin"),
    ("Xóa vĩnh viễn {} mục", "Delete {} item(s) permanently"),
    ("Nguồn và đích trùng nhau: {}", "Source and destination are the same: {}"),
    ("Không thể chép thư mục vào chính nó: {}", "Cannot copy a folder into itself: {}"),
    ("Không xóa được nguồn {}: {}", "Could not remove source {}: {}"),
    ("Bỏ qua (đã tồn tại): {}", "Skipped (already exists): {}"),
    ("Tạo thư mục {}: {}", "Create folder {}: {}"),
    ("Đã hủy", "Cancelled"),
    ("Nén", "Archives"),
    ("Ảnh", "Images"),
    ("Tài liệu", "Documents"),
    ("Vàng", "Yellow"),
    ("Xanh lá", "Green"),
    ("Xanh dương", "Blue"),
    ("Đỏ", "Red"),
    ("Cam", "Orange"),
    ("Tím", "Purple"),
    ("Hồng", "Pink"),
    ("Xám", "Gray"),
    ("Đã thêm vào thanh công cụ", "Added to toolbar"),
    ("Cây thư mục  (F9)", "Folder tree  (F9)"),
    ("Khung xem trước  (Ctrl+Q)", "Preview pane  (Ctrl+Q)"),
    ("Icon file theo Windows", "Windows file icons"),
    ("Lên thư mục cha (Backspace)", "Go to parent folder (Backspace)"),
    ("Làm mới (Ctrl+R)", "Refresh (Ctrl+R)"),
    ("Mở CMD tại thư mục hiện tại", "Open CMD in current folder"),
    ("Cây", "Tree"),
    ("Bật/tắt cây thư mục (F9)", "Show/hide folder tree (F9)"),
    ("Xem trước", "Preview"),
    ("Bật/tắt khung xem trước (Ctrl+Q)", "Show/hide preview pane (Ctrl+Q)"),
    (
        "Bấm: mở các file đang chọn bằng ứng dụng này. Có thể kéo file thả vào nút.",
        "Click: open the selected files with this app. You can also drop files onto the button.",
    ),
    ("Làm mới cây", "Refresh tree"),
    ("Tới thư mục hiện tại", "Go to current folder"),
    ("Thư mục yêu thích", "Favorite folders"),
    ("Thư mục người dùng", "Home folder"),
    ("Thư mục cha", "Parent folder"),
    ("Gốc ổ đĩa", "Drive root"),
    ("Quay lại (Alt+←)", "Back (Alt+←)"),
    ("Tab mới (Ctrl+T)", "New tab (Ctrl+T)"),
    ("Bấm để sửa đường dẫn (Ctrl+L)", "Click to edit path (Ctrl+L)"),
    (
        "Dùng trình xem trước của Windows cho PDF, Word, Excel… (giống Explorer)",
        "Use Windows preview handlers for PDF, Word, Excel… (like Explorer)",
    ),
    ("Mở bằng {}", "Open with {}"),
    ("Sao chép vào {}", "Copy to {}"),
    ("Thêm vào thanh công cụ", "Add to toolbar"),
    ("Sao chép vào {} (Shift: di chuyển)", "Copy to {} (Shift: move)"),
    ("📄 {} mục", "📄 {} item(s)"),
    (
        "Thả lên thanh công cụ để thêm nút, thả vào khung file để sao chép",
        "Drop on the toolbar to add a button, or on a file panel to copy",
    ),
    ("Mở file đang chọn", "Open selected files"),
    ("Bấm nút sẽ mở các file đang chọn bằng ứng dụng này", "Clicking the button opens the selected files with this app"),
    ("Đang mở bằng trình xem của Windows…", "Opening with Windows previewer…"),
    ("Bật/tắt khung xem trước", "Show / hide preview pane"),
    ("Bật/tắt cây thư mục", "Show / hide folder tree"),
    ("Kéo file vào nút ứng dụng / khung kia", "Drag files onto an app button / the other panel"),
    ("Mở bằng ứng dụng, hoặc sao chép (Shift: di chuyển)", "Open with that app, or copy (Shift: move)"),
    (
        "Chuột phải hiện menu của Windows (Shift+chuột phải: thêm lệnh mở rộng)",
        "Right-click shows the Windows menu (Shift+right-click: extended commands)",
    ),
    ("Mở bằng (RCommander)", "Open with (RCommander)"),
    ("Sao chép sang khung kia", "Copy to other panel"),
    ("Di chuyển sang khung kia", "Move to other panel"),
    ("Menu chuột phải của Windows", "Windows context menu"),
    ("Kéo file ra Explorer / Desktop / ứng dụng khác", "Drag files out to Explorer / Desktop / other apps"),
    ("Sao chép, di chuyển hoặc đính kèm file", "Copy, move or attach the files"),
    ("Đang di chuyển {} mục vào {}", "Moving {} item(s) to {}"),
    ("Bỏ qua {} mục đang được tác vụ khác xử lý", "Skipped {} item(s) still in use by another operation"),
    ("Đang sao chép {} mục vào {}", "Copying {} item(s) to {}"),
    ("File đã tồn tại", "Files already exist"),
    ("{} mục đã có trong \"{}\":", "{} item(s) already exist in \"{}\":"),
    ("{} mục còn lại không trùng sẽ được chép bình thường.", "The other {} item(s) will be copied normally."),
    ("Bỏ qua file trùng", "Skip existing"),
    (
        "Đã có mục tên \"{}\" trong thư mục này. Gõ tên khác, hoặc chọn:",
        "An item named \"{}\" already exists in this folder. Type another name, or choose:",
    ),
    ("Mục đã có: {}", "Existing item: {}"),
    ("Sao chép với tên mới", "Copy with a new name"),
    ("Sao chép với tên mới…", "Copy with a new name…"),
    ("Sao chép một mục sang khung kia với tên mới", "Copy one item to the other panel with a new name"),
    ("Vào: {}", "Into: {}"),
    ("Đang kiểm tra tên trùng…", "Checking for an existing name…"),
    ("Mục đang sao chép: {}", "Item being copied: {}"),
    ("Dùng tên \"{}\"", "Use the name \"{}\""),
    ("Tên không được chứa các ký tự \\ / : * ? \" < > |", "The name cannot contain any of \\ / : * ? \" < > |"),
    ("Mục đang đổi tên: {}", "Item being renamed: {}"),
    ("Đổi thành \"{}\"", "Rename to \"{}\""),
    (
        "Thay file đã có bằng file này. Nội dung file cũ bị mất, không vào Thùng rác",
        "Replace the existing file with this one. The old content is lost and does not go to the Recycle Bin",
    ),
    (
        "Không ghi đè được \"{}\": một trong hai file đang được chương trình khác mở, hoặc file cũ là chỉ đọc",
        "Could not overwrite \"{}\": one of the two files is open in another program, or the old file is read-only",
    ),
    (
        "Không hỏi lại khi sao chép / di chuyển (chỉ hỏi khi có file trùng)",
        "Don't ask again when copying / moving (only ask when files already exist)",
    ),
    ("Trong: {}", "In: {}"),
    (
        "Hỏi xác nhận khi sao chép / di chuyển: F5, F6, dán, kéo thả (tắt: chỉ hỏi khi có file trùng)",
        "Confirm copy / move: F5, F6, paste, drag & drop (off: only ask when files already exist)",
    ),
    ("Tên thư mục trong dấu [ ]", "Folder names in [ ] brackets"),
    ("Không có tab nào vừa đóng", "No recently closed tabs"),
    ("Mở lại tab vừa đóng", "Reopen closed tab"),
    ("Màu sắc", "Colors"),
    ("Mẫu có sẵn:", "Presets:"),
    ("Tô màu dòng xen kẽ", "Alternate row colors"),
    ("Menu và nút kiểu tối", "Dark menus and buttons"),
    (
        "Màu chữ theo đuôi file (tab bên cạnh) và màu đánh dấu file được ưu tiên hơn màu chữ ở đây.",
        "Extension text colors (next tab) and file highlights take priority over the text colors here.",
    ),
    ("Sáng", "Light"),
    ("Tối", "Dark"),
    ("Nền danh sách", "List background"),
    ("Nền dòng xen kẽ", "Alternate row background"),
    ("Chữ (file)", "Text (files)"),
    ("Chữ (thư mục)", "Text (folders)"),
    ("Thanh chọn (khung đang dùng)", "Cursor bar (active panel)"),
    ("Chữ trên thanh chọn", "Cursor bar text"),
    ("Khung thanh chọn (khung kia)", "Cursor frame (inactive panel)"),
    ("Viền khung đang dùng", "Active panel border"),
    ("Chữ mục đánh dấu", "Marked item text"),
    ("Chữ mục đánh dấu trên thanh chọn", "Marked text on cursor bar"),
    ("Nền tiêu đề cột", "Column header background"),
    ("Chữ tiêu đề cột", "Column header text"),
    ("Nền đường dẫn (đang dùng)", "Path bar background (active)"),
    ("Chữ đường dẫn (đang dùng)", "Path bar text (active)"),
    ("Nền đường dẫn (khung kia)", "Path bar background (inactive)"),
    ("Chữ đường dẫn (khung kia)", "Path bar text (inactive)"),
    ("Windows (màu hệ thống)", "Windows (system colors)"),
    ("Bấm vào ô màu để mở bảng chọn màu.", "Click a color box to open the color picker."),
    (
        "Dùng màu chữ theo đuôi file (tắt: mọi file dùng màu chữ mặc định)",
        "Use text colors by extension (off: all files use the default text color)",
    ),
    ("Màu cơ bản", "Basic colors"),
    ("Màu gần đây", "Recent colors"),
    ("Bảng màu Windows…", "Windows color dialog…"),
    ("Mặc định Windows", "Windows default"),
    (
        "Bấm: mở các file đang chọn bằng ứng dụng này (không chọn file thì chỉ chạy ứng dụng).",
        "Click: open the selected files with this app (no file selected: just run the app).",
    ),
    ("Bấm: chỉ chạy ứng dụng.", "Click: just run the app."),
    (
        "Kéo file thả vào nút để mở bằng ứng dụng này. Chuột phải để đổi chế độ.",
        "Drop files onto the button to open them with this app. Right-click to change the mode.",
    ),
    ("Khi bấm nút:", "When clicked:"),
    ("Mở file đang chọn bằng ứng dụng này", "Open the selected files with this app"),
    ("Chỉ chạy ứng dụng", "Just run the app"),
    ("Tab xuống nhiều dòng khi mở nhiều tab", "Wrap tabs onto multiple rows"),
    ("Icon", "Icon"),
    ("Chọn icon từ file… (.ico, .png, .exe, .dll)", "Choose icon from file… (.ico, .png, .exe, .dll)"),
    ("Hoặc chọn emoji:", "Or pick an emoji:"),
    ("Icon mặc định", "Default icon"),
    ("🔍 Tìm file (cả thư mục con)…", "🔍 Find files (incl. subfolders)…"),
    (
        "Tìm theo tên trong thư mục hiện tại và mọi thư mục con. Dùng được ký tự đại diện: *.pdf, hoa*don*. Nhiều mẫu cách nhau bởi dấu ; (Alt+F7)",
        "Search by name in the current folder and all subfolders. Wildcards work: *.pdf, invoice*. Separate several patterns with ; (Alt+F7)",
    ),
    (
        "Bấm vào một thư mục để chuyển tới đó. Bấm chỗ trống để gõ đường dẫn (Ctrl+L).",
        "Click a folder to go there. Click empty space to type a path (Ctrl+L).",
    ),
    ("Kéo để đổi độ rộng cột. Bấm đúp để về mặc định.", "Drag to resize the column. Double-click to reset."),
    ("Bỏ lọc (Esc)", "Clear filter (Esc)"),
    ("Gõ chữ trong danh sách để lọc (tắt: nhảy tới file theo tên)", "Typing in the list filters it (off: jump to file by name)"),
    ("Bấm vào chỗ trống trong danh sách:", "Click on empty space in the list:"),
    ("Không làm gì", "Do nothing"),
    ("Bấm đúp: lên thư mục cha", "Double-click: go to parent folder"),
    ("Bấm một lần: lên thư mục cha", "Single click: go to parent folder"),
    ("mặc định", "default"),
    (
        "Dán một emoji (vd: ⭐) hoặc đường dẫn file .ico/.png/.exe/.dll. Để trống = icon mặc định.",
        "Paste an emoji (e.g. ⭐) or a path to an .ico/.png/.exe/.dll file. Empty = default icon.",
    ),
    ("Chọn icon", "Choose icon"),
    ("Icon / ảnh / chương trình", "Icons / images / programs"),
    ("{} / {} mục khớp", "{} / {} items match"),
    ("Đang tìm \"{}\"… {} kết quả", "Searching \"{}\"… {} results"),
    (
        "Tìm thấy {} kết quả cho \"{}\" • Ctrl+Enter: tới thư mục chứa file • Backspace: thoát",
        "Found {} results for \"{}\" • Ctrl+Enter: go to containing folder • Backspace: exit",
    ),
    ("Lọc danh sách (Backspace xóa bớt, Esc bỏ lọc). Dùng được *.pdf", "Filter the list (Backspace removes, Esc clears). *.pdf works"),
    ("Mở ô lọc", "Open filter box"),
    ("Tìm file trong thư mục hiện tại và thư mục con", "Find files in the current folder and subfolders"),
    ("Trong kết quả tìm kiếm: tới thư mục chứa file", "In search results: go to containing folder"),
    (
        "Bấm chuột (không giữ Ctrl/Shift) vào file khác thì bỏ chọn các file đang đánh dấu",
        "Clicking another file (without Ctrl/Shift) clears the marked files",
    ),
    ("Màu", "Color"),
    ("Màu hệ thống Windows", "Windows system colors"),
    ("Viền thanh chọn", "Cursor border"),
    ("Đảo màu mục đánh dấu", "Use inverted selection"),
    ("Mục đánh dấu được tô nền bằng màu đánh dấu", "Marked items are filled with the mark color"),
    ("Tô thanh chọn ở khung không dùng", "Use inactive selection color"),
    ("Thanh chọn dạng khung viền", "Use frame cursor"),
    ("Giữ màu theo đuôi file trên thanh chọn", "Allow overcolor (keep file type colors on the cursor)"),
    ("Độ sáng khung không dùng:", "Brightness of inactive panel:"),
    ("Thanh đường dẫn", "Current path"),
    ("Về mặc định Double Commander", "Reset to DC default"),
    ("Xem trước: bấm để di chuyển thanh chọn, Ctrl+bấm để đánh dấu.", "Preview: click to move the cursor, Ctrl+click to mark."),
    ("Màu chữ:", "Text color:"),
    ("Màu chữ thư mục:", "Folder text color:"),
    ("Nền:", "Background:"),
    ("Nền 2 (dòng xen kẽ):", "Background 2 (alternate rows):"),
    ("Màu đánh dấu:", "Mark color:"),
    ("Màu đánh dấu trên thanh chọn:", "Mark color on cursor:"),
    ("Màu thanh chọn:", "Cursor color:"),
    ("Chữ trên thanh chọn:", "Cursor text:"),
    ("Thanh chọn khung không dùng:", "Inactive cursor color:"),
    ("Màu đánh dấu khung không dùng:", "Inactive mark color:"),
    ("Nền tiêu đề cột:", "Column header background:"),
    ("Chữ tiêu đề cột:", "Column header text:"),
    ("Viền khung đang dùng:", "Active panel border:"),
    ("Chữ khung không dùng:", "Inactive text color:"),
    ("Nền khung không dùng:", "Inactive background:"),
    ("Clipboard không có file để dán", "Clipboard has no files to paste"),
    ("Sắp xếp theo", "Sort by"),
    ("Thuộc tính thư mục", "Folder properties"),
    ("Chuột phải vào chỗ trống / dòng ..", "Right-click empty space / the .. row"),
    ("Menu thư mục: Dán, New ▸, Mở CMD…", "Folder menu: Paste, New ▸, Open CMD…"),
    ("Bấm vào thư mục để mở, bấm vào file để chuyển tới file đó", "Click a folder to open it, click a file to go to it"),
    ("Không thể đưa vào Thùng rác", "Can't move to the Recycle Bin"),
    (
        "{} mục không đưa vào Thùng rác được: quá lớn so với dung lượng Thùng rác của ổ đĩa, hoặc ổ đĩa không có Thùng rác (USB, ổ mạng…).",
        "{} item(s) can't be moved to the Recycle Bin: too large for the drive's Recycle Bin, or the drive has no Recycle Bin (USB, network…).",
    ),
    ("Bạn có muốn xóa vĩnh viễn các mục này không? Không thể khôi phục lại.", "Delete these items permanently? This can't be undone."),
    ("Không xóa", "Don't delete"),
    ("Thanh cuộn danh sách file luôn hiện (tắt: chỉ hiện khi rê chuột)", "Always show the file list scrollbar (off: only on hover)"),
    ("Màu riêng:", "Custom color:"),
    ("Độ rộng:", "Width:"),
    ("Đánh dấu khung đang dùng:", "Active panel marker:"),
    ("Viền quanh khung", "Border around panel"),
    ("Vạch màu phía trên", "Color strip on top"),
    ("Vạch màu bên trái", "Color strip on the left"),
    ("Chỉ tô thanh đường dẫn", "Path bar color only"),
    ("Độ dày:", "Thickness:"),
    ("Màu:", "Color:"),
    ("Không đọc được file nén: {}", "Can't read the archive: {}"),
    ("{} thư mục, {} file • {} khi giải nén (nén: {})", "{} folder(s), {} file(s) • {} unpacked ({} packed)"),
    ("File nén trống", "The archive is empty"),
    ("✔ Tất cả nằm trong thư mục “{}”", "✔ Everything is inside the folder “{}”"),
    ("Có thể giải nén ngay tại đây (Extract here) mà không bị lẫn file.", "Safe to use Extract here: files won't be mixed with others."),
    ("⚠ Không có thư mục chung: {} thư mục và {} file nằm ngay ở gốc", "⚠ No common folder: {} folder(s) and {} file(s) at the top level"),
    ("Nên giải nén vào thư mục mới (Extract to “{}\\”).", "Better extract to a new folder (Extract to “{}\\”)."),
    ("🔒 Có file được đặt mật khẩu", "🔒 Some files are password-protected"),
    ("(file nén có quá nhiều mục, chỉ hiện một phần)", "(too many entries, only part of the archive is shown)"),
    ("{} file, {}", "{} file(s), {}"),
    (
        "🔒 File nén có mật khẩu cho cả danh sách file – cần mật khẩu mới xem được bên trong.",
        "🔒 The archive's file list is password-protected – a password is needed to see inside.",
    ),
    ("• ảnh động, {} khung hình", "• animated, {} frames"),
    (
        "Lăn chuột để phóng to / thu nhỏ, kéo để di chuyển ảnh, bấm đúp: vừa khung ↔ 100%",
        "Scroll to zoom in / out, drag to move the image, double-click: fit ↔ 100%",
    ),
    ("Đang mở…", "Opening…"),
    ("Tạm dừng (hoặc bấm vào video)", "Pause (or click the video)"),
    ("Phát (hoặc bấm vào video)", "Play (or click the video)"),
    ("Tắt / bật tiếng", "Mute / unmute"),
    ("Âm lượng", "Volume"),
    ("Phát video / nhạc ngay trong khung xem trước", "Play video / music right in the preview pane"),
    ("Tự phát khi chọn file", "Autoplay when selected"),
    (
        "{}: file đang được chương trình khác mở, hãy đóng chương trình đó rồi thử lại",
        "{}: the file is open in another program – close it and try again",
    ),
    ("Phát", "Play"),
    ("Bấm ▶ để phát", "Press ▶ to play"),
    ("Tự phát", "Autoplay"),
    (
        "Tự phát video / nhạc khi chọn file. Tắt: chỉ phát khi bấm ▶",
        "Play video / music as soon as the file is selected. Off: only when ▶ is pressed",
    ),
    ("1 khung", "1 panel"),
    (
        "Chỉ hiện 1 khung duyệt file, cao hết chiều dọc. Khung kia được giữ nguyên tới khi bật lại (Ctrl+F9)",
        "Show only one file panel, full height. The other panel is left untouched until you turn it back on (Ctrl+F9)",
    ),
    (
        "Đang ở chế độ 1 khung: bật lại 2 khung (Ctrl+F9) để dùng lệnh này",
        "Single panel mode: switch back to two panels (Ctrl+F9) to use this command",
    ),
    ("Sao chép tới…", "Copy to…"),
    ("Di chuyển tới…", "Move to…"),
    ("Chỉ 1 khung duyệt file  (Ctrl+F9)", "Single file panel  (Ctrl+F9)"),
    ("1 khung / 2 khung duyệt file", "Single / dual file panels"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_match() {
        for (vi, en) in EN {
            assert_eq!(vi.matches("{}").count(), en.matches("{}").count(), "{vi} / {en}");
        }
    }

    /// Mọi chuỗi dùng với tr()/t()/tf() trong mã nguồn phải có bản dịch
    #[test]
    fn all_strings_translated() {
        let keys: std::collections::HashSet<&str> = EN.iter().map(|(k, _)| *k).collect();
        let srcs = [
            include_str!("app.rs"),
            include_str!("preview.rs"),
            include_str!("fsutil.rs"),
            include_str!("config.rs"),
            include_str!("colorpick.rs"),
            include_str!("themeui.rs"),
            include_str!("archive.rs"),
            include_str!("video.rs"),
        ];
        let mut missing = Vec::new();
        for src in srcs {
            for pat in ["tr(\"", "t(\"", "tf(\""] {
                let mut rest = src;
                while let Some(i) = rest.find(pat) {
                    let prev = rest[..i].chars().last();
                    rest = &rest[i + pat.len()..];
                    if prev.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    // đọc literal (xử lý \" và \\)
                    let mut lit = String::new();
                    let mut chars = rest.chars();
                    while let Some(c) = chars.next() {
                        match c {
                            '\\' => match chars.next() {
                                Some('n') => lit.push('\n'),
                                Some(x) => lit.push(x),
                                None => {}
                            },
                            '"' => break,
                            _ => lit.push(c),
                        }
                    }
                    if !keys.contains(lit.as_str()) {
                        missing.push(lit);
                    }
                }
            }
        }
        assert!(missing.is_empty(), "Thiếu bản dịch: {missing:#?}");
    }

    #[test]
    fn format_fill() {
        set_english(true);
        assert_eq!(tf("{} trống / {}", &[&"1 GB", &"2 GB"]), "1 GB free / 2 GB");
        set_english(false);
        assert_eq!(tf("{} trống / {}", &[&"1 GB", &"2 GB"]), "1 GB trống / 2 GB");
    }
}
