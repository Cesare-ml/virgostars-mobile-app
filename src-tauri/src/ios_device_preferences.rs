//! iOS adapter for bounded non-personal display preferences, not chart storage.
use tauri::Manager;

#[tauri::command]
pub async fn device_preferences(
    app: tauri::AppHandle,
    request: crate::device_preferences::Request,
) -> crate::device_preferences::Response {
    match app.path().app_data_dir() {
        Ok(folder) => crate::device_preferences::handle(&folder, request),
        Err(_) => crate::device_preferences::unavailable(),
    }
}
