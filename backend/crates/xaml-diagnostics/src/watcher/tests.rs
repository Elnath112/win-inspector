use super::*;

#[test]
fn outline_requires_a_live_unprotected_path_to_the_same_dispatcher() {
    let mut live = LiveRows::default();
    live.insert(row(3, 2, 0));
    live.insert(row(2, 1, 0));
    assert_eq!(live.visual_root(3), None);
    live.insert(row(1, 0, 0));
    assert_eq!(live.visual_root(3), Some((1, 1)));
    live.insert(Row {
        thread: 2,
        ..row(2, 1, 0)
    });
    assert_eq!(live.visual_root(3), None);
    live.insert(Row {
        kind: "PasswordBox".into(),
        ..row(2, 1, 0)
    });
    assert_eq!(live.visual_root(3), None);
    live.insert(row(2, 3, 0));
    assert_eq!(live.visual_root(3), None);
    live.remove(3);
    assert_eq!(live.visual_root(3), None);
}
#[test]
fn extended_listener_accepts_both_callback_interfaces() {
    assert!(Callback2_Vtbl::matches(&Callback2::IID));
    assert!(Callback2_Vtbl::matches(&Callback::IID));
}

fn row(id: u64, parent: u64, index: u32) -> Row {
    Row {
        thread: 1,
        id,
        parent,
        children: 0,
        index,
        name: String::new(),
        kind: "Grid".into(),
        size: None,
    }
}
#[test]
fn late_parent_and_out_of_order_siblings_converge() {
    let mut live = LiveRows::default();
    let wait = Duration::from_secs(2);
    live.insert(row(1, 0, 0));
    live.insert(row(4, 2, 1));
    live.insert(row(3, 2, 0));
    assert!(!settled(&live, wait, wait));
    live.insert(row(2, 1, 0));
    assert!(settled(&live, wait, wait));
    assert_eq!(live.batch.rows[live.positions[&2]].children, 2);
    assert_eq!(live.batch.rows[live.positions[&4]].index, 1);
}
#[test]
fn repeated_add_and_move_preserve_the_branch() {
    let mut live = LiveRows::default();
    for item in [
        row(1, 0, 0),
        row(2, 1, 0),
        row(3, 1, 1),
        row(4, 2, 0),
        row(2, 1, 0),
    ] {
        live.insert(item);
    }
    assert_eq!(live.batch.rows[live.positions[&3]].index, 1);
    live.insert(row(2, 3, 0));
    assert_eq!(live.batch.rows[live.positions[&3]].index, 0);
    for id in [1, 2, 3] {
        assert_eq!(live.batch.rows[live.positions[&id]].children, 1);
    }
    assert_eq!(live.batch.rows[live.positions[&4]].parent, 2);
    live.remove(3);
    assert_eq!(live.batch.rows.len(), 1);
    assert_eq!(live.batch.rows[0].children, 0);
}
#[test]
fn stale_layout_cannot_overwrite_a_reused_handle() {
    let mut live = LiveRows::default();
    live.insert(row(1, 0, 0));
    live.pending_layout.insert(1, 1);
    live.remove(1);
    live.insert(row(1, 0, 0));
    live.pending_layout.insert(1, 3);
    live.finish_layout(1, 1, Some([10., 20.]));
    assert_eq!(live.batch.rows[0].size, None);
    live.finish_layout(1, 3, Some([30., 40.]));
    assert_eq!(live.batch.rows[0].size, Some([30., 40.]));
}
#[test]
fn waits_for_late_children_and_quiet_period() {
    let mut batch = LiveRows::default();
    let quiet = Duration::from_secs(1);
    let elapsed = Duration::from_secs(2);
    assert!(!settled(&batch, elapsed, quiet));
    batch.insert(Row {
        children: 1,
        ..row(1, 0, 0)
    });
    assert!(!settled(&batch, elapsed, quiet));
    batch.insert(row(2, 1, 0));
    assert!(!settled(&batch, elapsed, Duration::ZERO));
    assert!(!settled(&batch, Duration::from_millis(650), quiet));
    assert!(settled(&batch, elapsed, quiet));
    batch.remove(1);
    assert!(batch.batch.rows.is_empty());
}
#[test]
fn wide_branch_keeps_indices_after_removal() {
    let mut rows = LiveRows::default();
    for id in 1..=2001 {
        rows.insert(Row {
            id,
            parent: if id == 1 { 0 } else { 1 },
            thread: 1,
            index: id.saturating_sub(2) as u32,
            kind: "Grid".into(),
            name: String::new(),
            children: 0,
            size: None,
        });
    }
    rows.remove(2);
    assert_eq!(rows.batch.rows[rows.positions[&2001]].index, 1998);
    assert_eq!(rows.batch.rows[0].children, 1999);
    rows.remove(1);
    assert!(rows.positions.is_empty() && rows.spans.is_empty());
}

#[test]
fn removed_missing_parent_does_not_leave_stale_descendants() {
    let mut live = LiveRows::default();
    live.insert(row(1, 0, 0));
    live.insert(row(3, 2, 0));
    live.insert(row(4, 3, 0));
    live.pending_layout.insert(4, 1);
    live.remove(2);
    live.insert(row(2, 1, 0));
    assert!(live.pending_layout.is_empty());
    assert_eq!(live.batch.rows.len(), 2);
    assert_eq!(live.batch.rows[live.positions[&2]].children, 0);
}
