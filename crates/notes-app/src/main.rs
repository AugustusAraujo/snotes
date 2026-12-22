//! Ponto de entrada do binário de desktop (`samsung-notes`).
//!
//! Todo o app vive na lib `notes_app_lib` (também empacotada como `cdylib` para o Android,
//! cujo entry point é `notes_app_lib::android_main`).

fn main() -> eframe::Result<()> {
    notes_app_lib::run()
}
