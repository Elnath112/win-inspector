use serde::{Deserialize, Serialize};
use windows::core::GUID;
pub const CLSID: GUID = GUID::from_u128(0x39412b9a_20a6_46a3_8671_05a302380975);

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Batch {
    pub rows: Vec<Row>,
    #[serde(skip)]
    pub revision: u64,
    pub partial: bool,
    pub received: usize,
    pub elapsed_ms: u64,
    pub timed_out: bool,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Row {
    pub id: u64,
    pub thread: u32,
    pub parent: u64,
    pub index: u32,
    pub kind: String,
    pub name: String,
    pub children: u32,
    pub size: Option<[f64; 2]>,
}
