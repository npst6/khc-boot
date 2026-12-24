fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        if std::path::Path::new("assets/khc-icon.ico").exists() {
            res.set_icon("assets/khc-icon.ico");
        }
        res.set("ProductName", "KHC TechKit");
        res.set("FileDescription", "KHC TechKit - Hardware Diagnostics & Rescue");
        res.set("CompanyName", "Cong Ty TNHH Thuong Mai va Dich Vu KHC");
        res.set("LegalCopyright", "Copyright (c) 2026 KHC Company");
        res.set("OriginalFilename", "khc-techkit.exe");
        let level = if std::env::var("PROFILE").as_deref() == Ok("release") {
            "requireAdministrator"
        } else {
            "asInvoker"
        };
        res.set_manifest(&format!(
            r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="{level}" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}}"/>
    </application>
  </compatibility>
</assembly>"#,
        ));
        let _ = res.compile();
    }
}
