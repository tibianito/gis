//! Lets AI assistants point at things on the user's screen while they explain
//! them, through the Model Context Protocol. The assistant starts
//! `gis --mcp` and talks to it over stdin and stdout, one JSON-RPC message
//! per line. The calls to its tools become requests to the API of the gis
//! that is running (see `crate::api`), which is started if it is not.
//!
//! Only the protocol goes to stdout: anything else would break it.

mod client;
mod tools;

use std::io::{self, BufRead, Write};

use serde_json::{Value, json};

use crate::mcp::client::{Api, Http};
use crate::mcp::tools::Session;

/// The ones this follows; others get the last one of them that clients know well.
const PROTOCOL_VERSIONS: [&str; 4] = ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];
const DEFAULT_PROTOCOL_VERSION: &str = "2025-06-18";

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

/// For the assistant, on how to use the tools well.
const INSTRUCTIONS: &str = "\
gis draws on top of everything on the user's screen, so that you can point at \
things while you explain something or walk the user through a tutorial. The user sees \
each mark right away, and can go on using the computer: clicks go through.
1. Find where things are first: call screenshot and then pass its `screen` to the \
drawing tools, with coordinates read off that image. If screenshots are not allowed, \
call screen_info and use physical pixels.
2. point_at shows one thing, highlight an area, step numbers the steps of a tutorial, \
write adds a short note and spotlight darkens everything else. Leave a margin of about \
10 pixels around what you highlight, so that the mark does not cover it. Keep labels to \
a few words.
3. For the next step, pass replace_previous: true, so that the marks of the last one go \
away.
4. Call clear when you are done, or when the user moves on.
What is on the screen changes when the user does something: take a new screenshot then.";

/// Until the assistant closes stdin.
pub fn run() {
    let mut session = Session::new(Http::default());
    if let Err(error) = serve(io::stdin().lock(), io::stdout().lock(), &mut session) {
        eprintln!("The assistant cannot be talked to: {error}");
    }
}

fn serve(
    input: impl BufRead,
    mut output: impl Write,
    session: &mut Session<impl Api>,
) -> io::Result<()> {
    for line in input.split(b'\n') {
        let line = line?;
        let line = String::from_utf8_lossy(&line);
        let message = line.trim();
        if message.is_empty() {
            continue;
        }
        if let Some(answer) = answer(message, session) {
            // Its text never has line breaks: those in strings are escaped.
            writeln!(output, "{answer}")?;
            output.flush()?;
        }
    }
    Ok(())
}

/// To a line, if it needs one.
fn answer(line: &str, session: &mut Session<impl Api>) -> Option<Value> {
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        let message = "Parse error: each line has to be one JSON-RPC message";
        return Some(error(&Value::Null, PARSE_ERROR, message));
    };
    match message {
        Value::Array(messages) if messages.is_empty() => Some(error(
            &Value::Null,
            INVALID_REQUEST,
            "Invalid Request: the batch is empty",
        )),
        Value::Array(messages) => {
            let answers: Vec<Value> = messages
                .iter()
                .filter_map(|message| respond(message, session))
                .collect();
            (!answers.is_empty()).then_some(Value::Array(answers))
        }
        message => respond(&message, session),
    }
}

/// To one message. Notifications, and answers to requests, are not answered.
fn respond(message: &Value, session: &mut Session<impl Api>) -> Option<Value> {
    if !message.is_object() {
        return Some(error(&Value::Null, INVALID_REQUEST, "Invalid Request"));
    }
    let id = message.get("id");
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        let is_answer = message.get("result").is_some() || message.get("error").is_some();
        return match id {
            Some(id) if !is_answer => Some(error(id, INVALID_REQUEST, "Invalid Request")),
            _ => None,
        };
    };
    let id = id?;
    let params = message.get("params").cloned().unwrap_or_default();
    let result = match method {
        "initialize" => Ok(initialize(&params)),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools::list() })),
        "tools/call" => call(&params, session),
        _ => Err((METHOD_NOT_FOUND, format!("Method not found: {method}"))),
    };
    Some(match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, message)) => error(id, code, &message),
    })
}

fn initialize(params: &Value) -> Value {
    let asked = params["protocolVersion"].as_str();
    let version = asked
        .filter(|version| PROTOCOL_VERSIONS.contains(version))
        .unwrap_or(DEFAULT_PROTOCOL_VERSION);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": {} },
        "serverInfo": { "name": "gis", "version": env!("CARGO_PKG_VERSION") },
        "instructions": INSTRUCTIONS,
    })
}

/// What went wrong with the tool itself goes in its result, for the assistant
/// to read. Only calls to tools that do not exist are errors.
fn call(params: &Value, session: &mut Session<impl Api>) -> Result<Value, (i64, String)> {
    let Some(name) = params["name"].as_str() else {
        let message = "Invalid params: the name of the tool is missing";
        return Err((INVALID_PARAMS, message.into()));
    };
    let arguments = match &params["arguments"] {
        Value::Null => json!({}),
        arguments => arguments.clone(),
    };
    session
        .call(name, &arguments)
        .ok_or_else(|| (INVALID_PARAMS, format!("Unknown tool: {name}")))
}

fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message },
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::serve;
    use crate::mcp::client::{Api, ApiError};
    use crate::mcp::tools::Session;

    /// Has one screen, and draws anything.
    struct Fake;

    impl Api for Fake {
        fn get(&mut self, path: &str) -> Result<Value, ApiError> {
            Ok(match path {
                "/screens" => json!({ "screens": [{ "number": 1, "x": 0, "y": 0,
                    "width": 1920, "height": 1080, "scale": 1.0, "primary": true }] }),
                _ => json!({ "ids": [] }),
            })
        }

        fn post(&mut self, _: &str, _: &Value) -> Result<Value, ApiError> {
            Ok(json!({ "ids": [1] }))
        }
    }

    /// The answers to `lines`, one per line of the output.
    fn talk(lines: &[Value]) -> Vec<Value> {
        let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
        talk_raw(&lines.join("\n"))
    }

    fn talk_raw(input: &str) -> Vec<Value> {
        let mut output: Vec<u8> = Vec::new();
        serve(input.as_bytes(), &mut output, &mut Session::new(Fake)).unwrap();
        let output = String::from_utf8(output).unwrap();
        let answers = output
            .lines()
            .map(|line| serde_json::from_str(line).unwrap());
        answers.collect()
    }

    fn request(id: i64, method: &str, params: Value) -> Value {
        json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
    }

    #[test]
    fn initialize_answers_with_the_version_of_the_client_if_it_is_known() {
        let answers = talk(&[
            request(1, "initialize", json!({ "protocolVersion": "2025-03-26" })),
            request(2, "initialize", json!({ "protocolVersion": "1999-01-01" })),
            request(3, "initialize", json!({})),
        ]);
        let versions: Vec<_> = answers
            .iter()
            .map(|answer| answer["result"]["protocolVersion"].clone())
            .collect();
        assert_eq!(versions, ["2025-03-26", "2025-06-18", "2025-06-18"]);
        let result = &answers[0]["result"];
        assert_eq!(answers[0]["id"], 1);
        assert_eq!(answers[0]["jsonrpc"], "2.0");
        assert_eq!(result["capabilities"], json!({ "tools": {} }));
        assert_eq!(result["serverInfo"]["name"], "gis");
        assert!(
            result["instructions"]
                .as_str()
                .unwrap()
                .contains("replace_previous")
        );
    }

    #[test]
    fn notifications_are_never_answered() {
        let answers = talk(&[
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": {} }),
            json!({ "jsonrpc": "2.0", "method": "no/such/thing" }),
            json!({ "jsonrpc": "2.0", "id": 9, "result": {} }),
            request(7, "ping", json!({})),
        ]);
        assert_eq!(
            answers,
            [json!({ "jsonrpc": "2.0", "id": 7, "result": {} })]
        );
    }

    #[test]
    fn tools_are_listed_with_their_schemas() {
        let answers = talk(&[request(1, "tools/list", json!({}))]);
        let tools = answers[0]["result"]["tools"].as_array().unwrap();
        let names: Vec<_> = tools
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "screen_info",
                "screenshot",
                "point_at",
                "highlight",
                "step",
                "write",
                "spotlight",
                "clear"
            ]
        );
        for tool in tools {
            assert_eq!(tool["inputSchema"]["type"], "object", "{tool}");
        }
    }

    #[test]
    fn unknown_methods_and_broken_lines_are_errors() {
        let answers = talk_raw(
            "{\"jsonrpc\":\"2.0\",\"id\":\"a\",\"method\":\"resources/list\"}\n\
             {not json\r\n\
             \n\
             []\n\
             5\n",
        );
        let codes: Vec<_> = answers
            .iter()
            .map(|answer| answer["error"]["code"].clone())
            .collect();
        assert_eq!(codes, [-32601, -32700, -32600, -32600]);
        assert_eq!(answers[0]["id"], "a");
        assert_eq!(answers[1]["id"], Value::Null);
    }

    #[test]
    fn tools_answer_with_their_results_and_their_mistakes() {
        let answers = talk(&[
            request(
                1,
                "tools/call",
                json!({ "name": "point_at", "arguments": { "x": 5, "y": 5 } }),
            ),
            request(2, "tools/call", json!({ "name": "point_at" })),
            request(3, "tools/call", json!({ "name": "screen_info" })),
            request(
                4,
                "tools/call",
                json!({ "name": "teleport", "arguments": {} }),
            ),
        ]);
        let result = &answers[0]["result"];
        assert_eq!(result["isError"], false);
        let text = result["content"][0]["text"].as_str().unwrap();
        assert!(text.starts_with("Drawn (id 1)."), "{text}");
        assert_eq!(answers[1]["result"]["isError"], true);
        // Several lines of text, in one line of output.
        let info = answers[2]["result"]["content"][0]["text"].as_str().unwrap();
        assert!(info.contains('\n'));
        assert_eq!(answers[3]["error"]["code"], -32602);
        assert_eq!(answers.len(), 4);
    }

    #[test]
    fn batches_are_answered_together() {
        let answers = talk(&[json!([
            request(1, "ping", json!({})),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            request(2, "ping", json!({})),
        ])]);
        let [batch] = &answers[..] else {
            panic!("{answers:?}");
        };
        let ids: Vec<_> = batch
            .as_array()
            .unwrap()
            .iter()
            .map(|answer| answer["id"].clone())
            .collect();
        assert_eq!(ids, [1, 2]);
    }
}
