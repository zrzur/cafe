// The box program's icon on Windows (the same mark as the player)
fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../player/assets/icon.ico");
        res.set("FileDescription", "Zrzur Café server");
        res.set("ProductName", "Zrzur Café");
        let _ = res.compile();
    }
}
