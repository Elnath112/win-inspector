use inspector_core::{Node, Tree};
use serde_json::{Value, json};
use std::collections::HashMap;

fn index<'a>(node: &'a Node, map: &mut HashMap<&'a str, &'a Node>) {
    map.insert(&node.id, node);
    for child in &node.children {
        index(child, map);
    }
}

// Parent rows carry ordered IDs. Removing an edge also drops any now-unreachable descendants.
fn diff(node: &Node, previous: &HashMap<&str, &Node>, changes: &mut Vec<Value>) {
    let same = previous.get(node.id.as_str()).is_some_and(|old| {
        old.name == node.name
            && old.r#type == node.r#type
            && old.deferred == node.deferred
            && old.thread_id == node.thread_id
            && old.layout_size_dip == node.layout_size_dip
            && old
                .children
                .iter()
                .map(|n| &n.id)
                .eq(node.children.iter().map(|n| &n.id))
    });
    if !same {
        let mut row = json!({"id":node.id,"name":node.name,"type":node.r#type,
            "children":node.children.iter().map(|n|&n.id).collect::<Vec<_>>() });
        if node.deferred {
            row["deferred"] = Value::Bool(true);
        }
        if let Some(id) = node.thread_id {
            row["thread_id"] = json!(id);
        }
        if let Some(size) = node.layout_size_dip {
            row["layout_size_dip"] = json!(size);
        }
        changes.push(row);
    }
    for child in &node.children {
        diff(child, previous, changes)
    }
}

pub(super) fn encode(previous: &mut Tree, next: Option<Tree>, base: Option<u64>) -> Value {
    let Some(tree) = next else {
        return if base.is_some_and(|b| b != previous.sequence) {
            json!(previous)
        } else {
            Value::Null
        };
    };
    let result = if base == Some(previous.sequence) && previous.source == tree.source {
        let mut old = HashMap::new();
        index(&previous.root, &mut old);
        let mut changes = vec![];
        diff(&tree.root, &old, &mut changes);
        let mut delta = json!({"base":base,"sequence":tree.sequence,"source":tree.source,"partial":tree.partial,
            "observed_ms":tree.observed_ms,"rootId":tree.root.id});
        if let Some(counts) = &tree.counts {
            delta["counts"] = json!(counts);
        }
        // Move the patch instead of cloning every JSON row a second time.
        delta["changes"] = Value::Array(changes);
        delta
    } else {
        json!(tree)
    };
    *previous = tree;
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    fn node(id: usize) -> Node {
        Node {
            id: id.to_string(),
            name: "same".into(),
            r#type: "Window".into(),
            thread_id: None,
            deferred: false,
            layout_size_dip: None,
            children: vec![],
        }
    }
    fn tree(sequence: u64) -> Tree {
        let mut root = node(0);
        root.children = (1..=2048).map(node).collect();
        Tree {
            sequence,
            observed_ms: sequence,
            source: "Win32",
            partial: false,
            counts: None,
            root,
        }
    }
    #[test]
    fn sends_only_modified_rows_and_recovers_missing_base() {
        let mut old = tree(1);
        let mut next = tree(2);
        next.root.children[1023].name = "changed".into();
        let update = encode(&mut old, Some(next), Some(1));
        assert_eq!(update["changes"].as_array().unwrap().len(), 1);
        assert_eq!(update["changes"][0]["id"], "1024");
        assert_eq!(
            encode(&mut old, None, Some(0))["root"]["children"]
                .as_array()
                .unwrap()
                .len(),
            2048
        );
        assert!(encode(&mut old, None, Some(2)).is_null());
    }
}
