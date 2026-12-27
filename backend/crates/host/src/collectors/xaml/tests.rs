use super::*;
fn build(mut batch: Batch, partial: &mut bool) -> Result<Node, &'static str> {
    batch.received = batch.rows.len();
    summarize(batch, partial).map(|(root, _)| root)
}
fn connect(
    mut attempt: impl FnMut(u16) -> HRESULT,
    wait: impl FnMut(Duration),
    budget: Duration,
) -> Result<(), String> {
    connect_routes(&[()], |_, n| attempt(n), wait, budget)
}
#[test]
fn mixed_runtime_uses_preferred_tree_even_if_another_connects_at_one() {
    for status in [HRESULT(0), windows::Win32::Foundation::E_ACCESSDENIED] {
        let mut calls = 0;
        let result = connect_routes(
            &["preferred", "other"],
            |&route, n| {
                assert_eq!(route, "preferred");
                calls += 1;
                if n == 97 { status } else { MISSING }
            },
            |_| panic!("no retry"),
            ENDPOINT_WAIT,
        );
        assert_eq!(result.is_ok(), status.is_ok());
        assert_eq!(calls, 97);
    }
}
#[test]
fn missing_runtime_can_fall_back_but_never_connect_twice() {
    let mut calls = 0;
    let result = connect_routes(
        &[1, 2],
        |&route, n| {
            calls += 1;
            if route == 2 && n == 3 {
                HRESULT(0)
            } else {
                MISSING
            }
        },
        |_| panic!("no retry"),
        ENDPOINT_WAIT,
    );
    assert!(result.is_ok());
    assert_eq!(calls, usize::from(ENDPOINT_LIMIT) + 3);
}
#[test]
fn connection_search_stops_on_success_or_denial() {
    let mut attempts = vec![];
    let result = connect(
        |n| {
            attempts.push(n);
            if n == 1 {
                HRESULT(0x80070490u32 as i32)
            } else {
                HRESULT(0)
            }
        },
        |_| panic!("connected during the first pass"),
        ENDPOINT_WAIT,
    );
    assert!(result.is_ok());
    assert_eq!(attempts, [1, 2]);
    assert_eq!(
        connect(
            |n| {
                assert_eq!(n, 1);
                windows::Win32::Foundation::E_ACCESSDENIED
            },
            |_| panic!("access denied is final"),
            ENDPOINT_WAIT,
        ),
        Err("XAML access denied [InitializeXamlDiagnosticsEx 0x80070005]".into())
    );
}
#[test]
fn high_numbered_endpoint_is_reached_without_repeating_lower_numbers() {
    let mut calls = 0;
    let result = connect(
        |n| {
            calls += 1;
            assert_eq!(calls, n);
            if n == 9_999 { HRESULT(0) } else { MISSING }
        },
        |_| panic!("expected a single pass"),
        ENDPOINT_WAIT,
    );
    assert!(result.is_ok());
    assert_eq!(calls, 9_999);
}

#[test]
fn endpoint_may_appear_late_or_beyond_the_old_scan_limit() {
    let mut pass = 0;
    let mut waits = Vec::new();
    let result = connect(
        |number| {
            if number == 1 {
                pass += 1;
            }
            if pass == 2 && number == 17 {
                HRESULT(0)
            } else {
                MISSING
            }
        },
        |wait| waits.push(wait),
        ENDPOINT_WAIT,
    );
    assert!(result.is_ok());
    assert_eq!(waits.len(), 1);
}
#[test]
fn local_deadline_does_not_report_an_endpoint_hresult() {
    assert_eq!(
        connect(
            |_| panic!("deadline already expired"),
            |_| {},
            Duration::ZERO
        ),
        Err("XAML endpoint search timed out".into())
    );
    assert_eq!(
        connect(|_| MISSING, |_| {}, ENDPOINT_WAIT),
        Err("XAML endpoint missing [InitializeXamlDiagnosticsEx 0x80070490]".into())
    );
}
#[test]
fn first_empty_batch_does_not_end_the_session_or_lose_the_next_pick() {
    use std::{fs, thread};
    let token = format!("{:032x}", GUID::new().unwrap().to_u128());
    let dir = std::env::temp_dir().join(format!("inspector-test-{token}"));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("fake");
    fs::write(&file, b"fake").unwrap();
    let mut watcher = Watcher {
        owner: Default::default(),
        channel: Exchange::create(&token, None).unwrap(),
        _module: staging::Module::stage(&file, &dir, None).unwrap(),
        beat: 0,
        last: Instant::now(),
    };
    let writer = thread::spawn(move || {
        let mut observer = Exchange::open(&token, false).unwrap();
        observer
            .publish(&Batch {
                timed_out: true,
                ..Default::default()
            })
            .unwrap();
        let wait = |ready: &dyn Fn() -> bool| {
            let start = Instant::now();
            while !ready() {
                assert!(start.elapsed() < Duration::from_secs(2));
                thread::sleep(Duration::from_millis(5));
            }
        };
        wait(&|| observer.ready());
        observer
            .publish(&Batch {
                received: 1,
                rows: vec![row(7, 0, 0)],
                ..Default::default()
            })
            .unwrap();
        wait(&|| observer.pending_pick().is_some());
        assert_eq!(observer.pending_pick(), Some((-240, 75, 12, 8)));
        observer.answer_pick(
            1,
            &[Hit {
                id: 7,
                bounds: Some([-260, 40, -213, 90]),
            }],
        );
        wait(&|| observer.pending_pick().is_some());
        observer.fail(windows::Win32::Foundation::E_FAIL);
    });
    let (root, counts) = watcher.next(true, &mut false).unwrap().unwrap();
    assert_eq!(counts.included, 1);
    let hits = watcher.pick(-240, 75, 12, 8).unwrap();
    assert_eq!(hits[0].id, root.children[0].id);
    assert_eq!(hits[0].bounds, Some([-260, 40, -213, 90]));
    assert!(watcher.channel.request_pick(20, 40, 12, 8));
    writer.join().unwrap();
    assert_eq!(
        watcher.next(false, &mut false).err().unwrap(),
        "XAML connection failed [VisualTree 0x80004005]"
    );
    drop(watcher);
    fs::remove_file(file).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn wide_xaml_tree_has_no_count_cutoff() {
    let rows = (1..=2500).map(|id| row(id, 0, id as u32)).collect();
    let mut partial = false;
    let (_, stats) = summarize(
        Batch {
            rows,
            received: 2500,
            ..Default::default()
        },
        &mut partial,
    )
    .unwrap();
    assert_eq!(stats.included, 2500);
    assert!(!partial);
}
#[test]
fn twenty_one_elements_keep_fifteen_detached_then_rejoin() {
    let mut rows: Vec<Row> = (1..=6)
        .map(|id| row(id, if id <= 3 { 0 } else { id - 1 }, 0))
        .collect();
    rows.extend((7..=21).map(|id| row(id, if id == 7 { 100 } else { id - 1 }, 0)));
    let (root, stats) = summarize(
        Batch {
            received: 21,
            rows: rows.clone(),
            ..Default::default()
        },
        &mut false,
    )
    .unwrap();
    assert_eq!((stats.included, stats.detached, stats.roots), (21, 15, 3));
    assert_eq!(root.children.last().unwrap().id, "xaml-detached");
    rows.push(row(100, 1, 0));
    let (_, stats) = summarize(
        Batch {
            received: 22,
            rows,
            ..Default::default()
        },
        &mut false,
    )
    .unwrap();
    assert_eq!((stats.included, stats.detached), (22, 0));
}
#[test]
fn missing_children_are_distinct_from_filtered_children() {
    let mut parent = row(1, 0, 0);
    parent.children = 2;
    let mut partial = false;
    let rows = [parent, row(2, 1, 0), row(3, 1, 1)];
    for (len, expected) in [(2, 1), (3, 0)] {
        let (_, counts) = summarize(
            Batch {
                received: len,
                rows: rows[..len].to_vec(),
                ..Default::default()
            },
            &mut partial,
        )
        .unwrap();
        assert_eq!(counts.incomplete_parents, expected);
        assert_eq!(partial, expected > 0);
    }
}
#[test]
fn omitted_branches_are_counted_without_promoting_them() {
    let mut rows: Vec<Row> = (1..=XAML_DEPTH as u64 + 3)
        .map(|id| row(id, id - 1, 0))
        .collect();
    let mut password = row(1001, 0, 1);
    password.kind = "PasswordBox".into();
    rows.extend([
        password,
        row(1002, 1001, 0),
        row(1003, 1004, 0),
        row(1004, 1003, 0),
    ]);
    let (root, s) = summarize(
        Batch {
            received: rows.len(),
            rows,
            ..Default::default()
        },
        &mut false,
    )
    .unwrap();
    assert_eq!(
        (s.depth_limited, s.protected, s.cyclic, s.detached),
        (3, 1, 2, 0)
    );
    assert_eq!(s.incomplete_parents, 0);
    assert_eq!(s.included, XAML_DEPTH + 1);
    let mut leaf = &root;
    for depth in 1..=XAML_DEPTH {
        leaf = &leaf.children[0];
        assert_eq!(leaf.id, node_id(1, depth as u64));
    }
    assert!(leaf.children.is_empty());
    let frame = serde_json::json!({ "root": root });
    serde_json::to_writer(std::io::sink(), &frame).unwrap();
}
fn row(id: u64, parent: u64, index: u32) -> Row {
    Row {
        id,
        thread: 1,
        parent,
        index,
        kind: "Grid".into(),
        name: "same".into(),
        children: 0,
        size: None,
    }
}
#[test]
fn exchange_reuses_one_slot_and_signals_shutdown() {
    let token = format!("{:032x}", GUID::new().unwrap().to_u128());
    let mut receiver = Exchange::open(&token, true).unwrap();
    assert!(receiver.read().unwrap().is_none());
    let mut sender = Exchange::open(&token, false).unwrap();
    let mut item = row(1, 0, 0);
    item.size = Some([24., 36.]);
    sender
        .publish(&Batch {
            rows: vec![item],
            partial: true,
            received: 1,
            ..Default::default()
        })
        .unwrap();
    let mut partial = false;
    assert!(sender.publish(&Batch::default()).is_err());
    let tree = build(receiver.read().unwrap().unwrap(), &mut partial).unwrap();
    assert_eq!(tree.children[0].layout_size_dip, Some([24., 36.]));
    assert!(partial);
    assert!(receiver.read().unwrap().is_none());
    sender.publish(&Batch::default()).unwrap();
    assert!(receiver.read().unwrap().unwrap().rows.is_empty());
    receiver.pulse(true);
    assert_eq!(sender.pulse(false), 1);
    receiver.stop();
    assert!(sender.stopped());
    drop(sender);
    drop(receiver);
    assert!(Exchange::open(&token, false).is_err());
}
#[test]
fn counts_exclude_synthetic_root_and_report_orphans() {
    let mut partial = false;
    let (_, stats) = summarize(
        Batch {
            received: 3,
            rows: vec![row(1, 0, 0), row(2, 0, 1), row(3, 9, 0)],
            ..Default::default()
        },
        &mut partial,
    )
    .unwrap();
    assert_eq!((stats.received, stats.included, stats.roots), (3, 3, 2));
    assert!(partial);
}
#[test]
fn preserves_order_and_identity() {
    let mut partial = false;
    let root = build(
        Batch {
            rows: vec![row(8, 0, 1), row(4, 0, 0)],
            partial: false,
            ..Default::default()
        },
        &mut partial,
    )
    .unwrap();
    assert_eq!(root.children[0].id, "xaml-1-4");
    assert_eq!(root.children[1].id, "xaml-1-8");
    assert!(!partial);
}
#[test]
fn missing_roots_and_duplicate_handles_fail() {
    for rows in [vec![], vec![row(1, 1, 0)], vec![row(1, 0, 0), row(1, 0, 1)]] {
        assert!(
            build(
                Batch {
                    rows,
                    partial: false,
                    ..Default::default()
                },
                &mut false
            )
            .is_err()
        );
    }
}
#[test]
fn protected_children_are_not_exposed() {
    let mut password = row(1, 0, 0);
    password.kind = "PasswordBox".into();
    let mut partial = false;
    let root = build(
        Batch {
            rows: vec![password, row(2, 1, 0), row(3, 9, 0)],
            partial: false,
            ..Default::default()
        },
        &mut partial,
    )
    .unwrap();
    assert!(root.children[0].children.is_empty() && root.children[0].name.is_empty() && partial);
}
