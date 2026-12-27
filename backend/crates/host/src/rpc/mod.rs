mod frames;
mod protocol;
mod transport;

use std::io;

use serde_json::{Value, json};

use protocol::{Request, Response};

pub fn run() -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();

    let mut session = None;
    transport::serve(stdin.lock(), stdout.lock(), |msg| {
        handle_message(msg, &mut session)
    })
}

fn handle_message(
    message: Value,
    session: &mut Option<(crate::session::Session, inspector_core::Tree)>,
) -> Option<Response> {
    let invalid_request = || Response::error(Value::Null, -32600, "Invalid Request");

    let Some(object) = message.as_object() else {
        return Some(invalid_request());
    };

    let has_id = object.contains_key("id");
    if !matches!(
        object.get("id"),
        None | Some(Value::Null | Value::String(_) | Value::Number(_))
    ) {
        return Some(invalid_request());
    }

    let request: Request = match serde_json::from_value(message) {
        Ok(request) => request,
        Err(_) => return Some(invalid_request()),
    };

    if request.jsonrpc != "2.0" {
        return Some(invalid_request());
    }

    let response_id = request.id.unwrap_or(Value::Null);

    let response = match request.params {
        Some(ref params) if !params.is_object() && !params.is_array() => {
            Response::error(response_id, -32602, "Invalid params")
        }
        _ => match request.method.as_str() {
            "system.ping" => Response::success(
                response_id,
                json!({
                    "status": "ok"
                }),
            ),

            "system.info" => Response::success(
                response_id,
                json!({
                    "name": env!("CARGO_PKG_NAME"),
                    "version": env!("CARGO_PKG_VERSION")
                }),
            ),

            "targets.list" if has_id => {
                let include_hidden = match request.params.as_ref() {
                    None => false,
                    Some(Value::Object(params)) => match params.get("includeHidden") {
                        None => false,
                        Some(Value::Bool(enabled)) => *enabled,
                        _ => {
                            return Some(Response::error(
                                response_id,
                                -32602,
                                "Invalid includeHidden",
                            ));
                        }
                    },
                    _ => return Some(Response::error(response_id, -32602, "Invalid params")),
                };
                match crate::targets::list(include_hidden) {
                    Ok(targets) => Response::success(response_id, json!(targets)),
                    Err(e) => Response::error(response_id, -32001, e),
                }
            }
            "targets.pickWindow" if has_id => {
                #[derive(serde::Deserialize)]
                #[serde(rename_all = "camelCase", deny_unknown_fields)]
                struct WindowRequest {
                    x: i32,
                    y: i32,
                    own_pid: u32,
                }
                let Ok(pick) =
                    serde_json::from_value::<WindowRequest>(request.params.unwrap_or_default())
                else {
                    return Some(Response::error(response_id, -32602, "Invalid pick request"));
                };
                Response::success(
                    response_id,
                    json!(crate::targets::pick_window(pick.x, pick.y, pick.own_pid)),
                )
            }
            "targets.pickNode" if has_id => {
                #[derive(serde::Deserialize)]
                #[serde(rename_all = "camelCase", deny_unknown_fields)]
                struct NodeRequest {
                    x: i32,
                    y: i32,
                    own_pid: u32,
                    id: String,
                    source: String,
                }
                let Ok(pick) =
                    serde_json::from_value::<NodeRequest>(request.params.unwrap_or_default())
                else {
                    return Some(Response::error(response_id, -32602, "Invalid pick request"));
                };
                if pick.id.is_empty() || !matches!(pick.source.as_str(), "Win32" | "UIA") {
                    return Some(Response::error(response_id, -32602, "Invalid pick source"));
                }
                match crate::targets::pick_node(
                    pick.x,
                    pick.y,
                    pick.own_pid,
                    &pick.id,
                    &pick.source,
                ) {
                    Ok(hit) => Response::success(response_id, json!({ "nodes": hit.as_slice() })),
                    Err(error) => Response::error(response_id, -32002, error),
                }
            }
            "targets.revealUia" if has_id => {
                #[derive(serde::Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Reveal {
                    x: i32,
                    y: i32,
                    node: String,
                }
                let Ok(Reveal { x, y, node }) =
                    serde_json::from_value::<Reveal>(request.params.unwrap_or_default())
                else {
                    return Some(Response::error(response_id, -32602, "Invalid UIA pick"));
                };
                if node.len() > 1024
                    || !node.strip_prefix("uia:").is_some_and(|id| {
                        id.split(':').count() <= 64
                            && id.split(':').all(|part| part.parse::<i32>().is_ok())
                    })
                {
                    return Some(Response::error(response_id, -32602, "Invalid UIA node"));
                }
                match session.as_mut() {
                    Some((active, tree)) => match active.reveal_uia(tree, x, y, &node) {
                        Ok(accepted) => Response::success(response_id, json!(accepted)),
                        Err(error) => Response::error(response_id, -32002, error),
                    },
                    None => Response::error(response_id, -32003, "No active session"),
                }
            }
            "targets.highlight" if has_id => {
                #[derive(serde::Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Highlight {
                    node: Option<String>,
                    rgb: Option<u32>,
                }
                let selection =
                    match serde_json::from_value::<Highlight>(request.params.unwrap_or_default()) {
                        Ok(Highlight {
                            node: Some(id),
                            rgb: Some(rgb),
                        }) if !id.is_empty() && id.len() <= 1024 && rgb <= 0xffffff => {
                            Some((id, rgb))
                        }
                        Ok(Highlight {
                            node: None,
                            rgb: None,
                        }) => None,
                        _ => {
                            return Some(Response::error(
                                response_id,
                                -32602,
                                "Invalid highlight request",
                            ));
                        }
                    };
                match session.as_mut() {
                    Some((active, tree)) => {
                        active.highlight(selection, tree);
                        Response::success(response_id, Value::Null)
                    }
                    None => Response::error(response_id, -32003, "No active session"),
                }
            }
            "targets.pickXaml" if has_id => {
                #[derive(serde::Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Point {
                    x: i32,
                    y: i32,
                }
                let Ok(point) = serde_json::from_value::<Point>(request.params.unwrap_or_default())
                else {
                    return Some(Response::error(response_id, -32602, "Invalid pick request"));
                };
                // Picking never opens a diagnostic session or invalidates the live tree.
                match session.as_mut() {
                    Some((active, _)) => match active.pick_xaml(point.x, point.y) {
                        Ok(nodes) => Response::success(response_id, json!({ "nodes": nodes })),
                        Err(error) => Response::error(response_id, -32002, error),
                    },
                    None => Response::error(response_id, -32003, "No active session"),
                }
            }
            "targets.next" if has_id => {
                let params = request.params.as_ref();
                let base = match params.and_then(|p| p.get("base")) {
                    None => None,
                    Some(value) => match value.as_u64() {
                        Some(n) => Some(n),
                        None => return Some(Response::error(response_id, -32602, "Invalid base")),
                    },
                };
                match session.as_mut() {
                    Some((active, previous)) => match active.next(Some(previous)) {
                        Ok(tree) => {
                            let result = frames::encode(previous, tree, base);
                            active.refresh_outline(previous);
                            Response::success(response_id, result)
                        }
                        Err(e) => {
                            session.take();
                            Response::error(response_id, -32002, e)
                        }
                    },
                    None => Response::error(response_id, -32003, "No active session"),
                }
            }
            "targets.capture" if has_id => {
                let params = request.params.unwrap_or_default();
                match (params["id"].as_str(), params["source"].as_str()) {
                    (Some(id), Some(source))
                        if matches!(source, "Win32" | "UIA")
                            || (source == "XAML" && params["diagnosticConsent"] == true) =>
                    {
                        session.take();
                        match crate::session::Session::open(id, source).and_then(|mut active| {
                            let tree = active.next(None)?.ok_or("Missing initial tree")?;
                            let initial = json!(tree);
                            *session = Some((active, tree));
                            Ok(initial)
                        }) {
                            Ok(tree) => Response::success(response_id, tree),
                            Err(e) => Response::error(response_id, -32002, e),
                        }
                    }
                    _ => Response::error(response_id, -32602, "Invalid params"),
                }
            }
            _ => Response::error(response_id, -32601, "Method not found"),
        },
    };

    if has_id { Some(response) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_pick_requests_never_fall_back_to_picking_a_new_target() {
        for (method, params) in [
            (
                "targets.pickWindow",
                json!({"x":0,"y":1,"ownPid":2,"id":"synthetic","source":"Win32"}),
            ),
            ("targets.pickWindow", json!({"x":1.5,"y":1,"ownPid":2})),
            ("targets.pickNode", json!({"x":0,"y":1,"ownPid":2})),
            (
                "targets.pickNode",
                json!({"x":0,"y":1,"ownPid":2,"source":"Win32"}),
            ),
            (
                "targets.pickNode",
                json!({"x":0,"y":1,"ownPid":2,"id":"synthetic"}),
            ),
            (
                "targets.pickNode",
                json!({"x":0,"y":1,"ownPid":2,"id":"synthetic","source":"XAML"}),
            ),
        ] {
            let reply = handle_message(
                json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}),
                &mut None,
            )
            .unwrap();
            assert_eq!(json!(reply)["error"]["code"], -32602);
        }
    }

    #[test]
    fn listing_hidden_windows_requires_a_boolean_flag() {
        for params in [
            json!([]),
            json!({"includeHidden": 1}),
            json!({"includeHidden": "true"}),
            json!({"includeHidden": null}),
        ] {
            let reply = handle_message(
                json!({"jsonrpc":"2.0","id":1,"method":"targets.list","params":params}),
                &mut None,
            )
            .unwrap();
            assert_eq!(json!(reply)["error"]["code"], -32602);
        }
    }

    #[test]
    fn invalid_base_is_rejected_and_notifications_stay_silent() {
        for base in [json!(-1), json!("1"), json!(1.5), Value::Null] {
            let reply = handle_message(
                json!({"jsonrpc":"2.0","id":1,"method":"targets.next","params":{"base":base}}),
                &mut None,
            )
            .unwrap();
            assert_eq!(json!(reply)["error"]["code"], -32602);
        }
        assert!(
            handle_message(json!({"jsonrpc":"2.0","method":"targets.list"}), &mut None).is_none()
        );
    }

    #[test]
    fn uia_extension_requires_a_session_and_never_accepts_a_caller_supplied_path() {
        for (params, code) in [
            (json!({"x":-12,"y":20,"node":"uia:42:-7"}), -32003),
            (json!({"x":1,"y":0,"node":"uia:42","path":[]}), -32602),
            (json!({"x":0,"y":1,"node":"uia:1:"}), -32602),
            (json!({"x":0,"y":1,"node":"xaml-1-1"}), -32602),
            (json!({"x":0.25,"y":1,"node":"uia:1"}), -32602),
        ] {
            let reply = handle_message(
                json!({"jsonrpc":"2.0","id":1,"method":"targets.revealUia","params":params}),
                &mut None,
            )
            .unwrap();
            assert_eq!(json!(reply)["error"]["code"], code);
        }
    }

    #[test]
    fn xaml_picking_requires_an_existing_session_and_only_accepts_physical_points() {
        for (params, code) in [
            (json!({"x":-110,"y":5}), -32003),
            (json!({"x":1.5,"y":5}), -32602),
            (json!({"x":1,"y":5,"id":"other"}), -32602),
            (json!({"x":1,"y":2147483648u64}), -32602),
        ] {
            let reply = handle_message(
                json!({"jsonrpc":"2.0","id":1,"method":"targets.pickXaml","params":params}),
                &mut None,
            )
            .unwrap();
            assert_eq!(json!(reply)["error"]["code"], code);
        }
    }

    #[test]
    fn highlight_rejects_geometry_and_never_opens_a_session() {
        for (params, code) in [
            (json!({"node":"n","rgb":123,"bounds":[1,2,3,4]}), -32602),
            (json!({"node":"","rgb":1}), -32602),
            (json!({"node":"n","rgb":16777216}), -32602),
            (json!({"node":"n","rgb":0}), -32003),
            (json!({}), -32003),
        ] {
            let result = handle_message(
                json!({"jsonrpc":"2.0","id":1,"method":"targets.highlight","params":params}),
                &mut None,
            )
            .unwrap();
            assert_eq!(json!(result)["error"]["code"], code);
        }
    }
    #[test]
    fn next_without_session_does_not_start_a_collector() {
        let response = handle_message(
            json!({"jsonrpc":"2.0","id":4,"method":"targets.next"}),
            &mut None,
        )
        .unwrap();
        assert_eq!(json!(response)["error"]["code"], -32003);
    }
    #[test]
    fn rejects_xaml_without_explicit_consent() {
        for consent in [Value::Null, json!(false), json!("true")] {
            let response = handle_message(
                json!({
                    "jsonrpc":"2.0","id":1,"method":"targets.capture",
                    "params":{"id":"synthetic","source":"XAML","diagnosticConsent":consent}
                }),
                &mut None,
            )
            .unwrap();
            assert_eq!(json!(response)["error"]["code"], -32602);
        }
    }
}
