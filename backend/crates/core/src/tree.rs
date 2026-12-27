use serde::Serialize;
#[derive(Serialize)]
pub struct Tree {
    pub sequence: u64,
    pub source: &'static str,
    pub observed_ms: u64,
    pub partial: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counts: Option<CollectionCounts>,
    pub root: Node,
}

#[derive(Default, PartialEq, Serialize)]
pub struct CollectionCounts {
    pub received: usize,
    pub included: usize,
    pub roots: usize,
    pub detached: usize,
    pub incomplete_parents: usize,
    pub protected: usize,
    pub depth_limited: usize,
    pub cyclic: usize,
    pub elapsed_ms: u64,
    pub timed_out: bool,
}

#[derive(PartialEq, Serialize)]
pub struct Node {
    // Compare only inside a single active session. Providers may recycle identifiers.
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<u32>,
    pub r#type: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout_size_dip: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub deferred: bool,
    pub children: Vec<Node>,
}
