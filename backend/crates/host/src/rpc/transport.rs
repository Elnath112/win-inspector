use std::io::{self, BufRead, Read, Write};

use serde_json::Value;

use super::protocol::Response;

pub fn serve(
    mut reader: impl BufRead,
    mut writer: impl Write,
    mut handler: impl FnMut(Value) -> Option<Response>,
) -> io::Result<()> {
    // Requests contain only small identifiers and control flags. Tree responses
    // have a separate, unbounded line length and are written directly to stdout.
    const MAX_REQUEST: u64 = 16 * 1024;
    let mut line = Vec::new();
    loop {
        line.clear();
        let len = reader
            .by_ref()
            .take(MAX_REQUEST + 1)
            .read_until(b'\n', &mut line)?;
        if len == 0 {
            break;
        }
        let response = if len as u64 > MAX_REQUEST {
            if !line.ends_with(b"\n") {
                reader.skip_until(b'\n')?;
            }
            Some(Response::error(Value::Null, -32600, "Request too large"))
        } else {
            match serde_json::from_slice::<Value>(&line) {
                Ok(message) => handler(message),
                Err(_) => Some(Response::error(Value::Null, -32700, "Parse error")),
            }
        };

        if let Some(response) = response {
            serde_json::to_writer(&mut writer, &response)?;
            writer.write_all(b"\n")?;
            writer.flush()?;
        }
    }

    Ok(())
}

#[test]
fn bad_input_does_not_consume_the_next_request() {
    let mut input = vec![b'x'; 32 * 1024];
    input.extend_from_slice(b"\n\xff\n1\n");
    let mut output = Vec::new();
    serve(input.as_slice(), &mut output, |id| {
        Some(Response::success(id, Value::Null))
    })
    .unwrap();
    let replies: Vec<Value> = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(replies.len(), 3);
    assert_eq!(replies[0]["error"]["code"], -32600);
    assert_eq!(replies[1]["error"]["code"], -32700);
    assert_eq!(replies[2]["id"], 1);
}
