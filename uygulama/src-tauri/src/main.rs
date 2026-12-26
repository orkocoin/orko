// Windows'ta sürüm derlemesinde konsol penceresi açılmasın
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    wh_uygulama_lib::run()
}
