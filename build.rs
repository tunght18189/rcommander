// Nhúng icon, manifest và thông tin phiên bản vào file .exe (chỉ khi build cho Windows)
fn main() {
    println!("cargo:rerun-if-changed=resources/app.rc");
    println!("cargo:rerun-if-changed=resources/rcommander.ico");
    println!("cargo:rerun-if-changed=resources/rcommander.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let v: Vec<u32> = env!("CARGO_PKG_VERSION").split('.').map(|x| x.parse().unwrap_or(0)).collect();
    let (a, b, c) = (v.first().copied().unwrap_or(0), v.get(1).copied().unwrap_or(0), v.get(2).copied().unwrap_or(0));
    let ver = env!("CARGO_PKG_VERSION");
    let rc = format!(
        r#"#pragma code_page(65001)
1 ICON "rcommander.ico"
1 24 "rcommander.manifest"
1 VERSIONINFO
FILEVERSION {a},{b},{c},0
PRODUCTVERSION {a},{b},{c},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "RCommander"
      VALUE "FileDescription", "RCommander - dual-pane file manager"
      VALUE "FileVersion", "{ver}"
      VALUE "InternalName", "RCommander"
      VALUE "OriginalFilename", "RCommander.exe"
      VALUE "ProductName", "RCommander"
      VALUE "ProductVersion", "{ver}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    std::fs::write("resources/app.rc", rc).expect("ghi app.rc");
    embed_resource::compile("resources/app.rc", embed_resource::NONE).manifest_optional().expect("nhúng tài nguyên");
}
