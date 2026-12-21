//! Cameras on Linux and macOS: not drawn into recordings yet, so none are
//! listed and the camera switch stays off (the window says why).

use serde::Serialize;

#[derive(Serialize, Clone, Debug)]
pub struct CameraInfo {
    pub id: String,
    pub name: String,
}

pub fn list() -> Vec<CameraInfo> {
    Vec::new()
}

#[tauri::command]
pub async fn set_camera_bubble(_options: Option<serde_json::Value>) -> Result<(), String> {
    Ok(())
}
