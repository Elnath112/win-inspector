use serde::Serialize;

#[derive(Serialize)]
pub struct Target {
    pub id: String,
    pub pid: u32,
    pub title: String,
    pub class: String,
    pub observed_ms: u64,
}
