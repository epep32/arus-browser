// Jendela konsol disembunyikan di Windows versi release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    arus_lib::run()
}
