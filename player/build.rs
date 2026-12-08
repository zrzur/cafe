fn main() {
    slint_build::compile("ui/app.slint").expect("the window compiles");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "Zrzur Café");
        res.set("FileDescription", "Zrzur Café");
        let _ = res.compile();
    }
}
