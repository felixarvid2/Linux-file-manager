//! The connection to the agent: ACP (Agent Client Protocol), JSON-RPC 2.0
//! over a WebSocket to `goose serve`, as the other programs of the LFS build
//! speak it (agent/cosmic-applet-ai/src/acp.rs there).
//!
//! Stowfold tells goose that it lends out neither files nor a terminal: the
//! agent only gets what is written in the questions.

use std::collections::HashMap;
use std::time::Duration;

use cosmic::iced::{Subscription, stream};
use futures::channel::mpsc::Sender;
use futures::{SinkExt, StreamExt};
use serde_json::{Value, json};
use stowfold_core::{agent, tr};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::{Error, Message as Ws};

/// Where goose works: the agent's own home, not the user's.
const PLACE: &str = "/var/lib/ai";

#[derive(Debug, Clone)]
pub enum Event {
    /// First of all: where to send commands.
    Ready(UnboundedSender<Command>),
    /// The agent can be asked, and remembers nothing.
    Open,
    /// The last one: why there is no connection.
    Lost(String),
    Text(String),
    Tool {
        id: String,
        title: String,
    },
    ToolFailed(String),
    Permission(Permission),
    /// The answer is complete; the flag: because it was stopped.
    Ended(bool),
    Failed(String),
}

/// The agent wants to use one of its tools.
#[derive(Debug, Clone, PartialEq)]
pub struct Permission {
    pub request: Value,
    pub title: String,
    pub arguments: String,
    once: Option<String>,
    deny: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Command {
    Prompt(String),
    Cancel,
    Answer(Permission, bool),
}

/// One connection, from now until it is lost or no longer asked for.
pub fn connect(turn: u64, url: String) -> Subscription<(u64, Event)> {
    Subscription::run_with((turn, url), |(turn, url)| {
        let (turn, url) = (*turn, url.clone());
        stream::channel(64, async move |mut out: Sender<(u64, Event)>| {
            let (tx, mut rx) = unbounded_channel();
            let _ = out.send((turn, Event::Ready(tx))).await;
            let why = talk(turn, &url, agent::secret(), &mut out, &mut rx).await;
            let _ = out.send((turn, Event::Lost(why))).await;
        })
    })
}

#[derive(Clone, Copy)]
enum Pending {
    Hello,
    Session,
    Prompt,
}

#[derive(Default)]
struct Talk {
    last: u64,
    pending: HashMap<u64, Pending>,
    session: Option<String>,
    asking: bool,
    tools: HashMap<String, String>,
}

impl Talk {
    fn request(&mut self, what: Pending, method: &str, params: Value) -> Value {
        self.last += 1;
        self.pending.insert(self.last, what);
        json!({"jsonrpc": "2.0", "id": self.last, "method": method, "params": params})
    }

    fn hello(&mut self) -> Value {
        self.request(
            Pending::Hello,
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false},
                "clientInfo": {"name": "stowfold", "version": env!("CARGO_PKG_VERSION")},
            }),
        )
    }

    /// What a message from goose means, and what to answer at once.
    fn heard(&mut self, m: &Value) -> Result<(Option<Event>, Option<Value>), String> {
        let params = m.get("params").unwrap_or(&Value::Null);
        match (m.get("method").and_then(Value::as_str), m.get("id")) {
            (Some("session/update"), None) => Ok((self.news(params.get("update").unwrap_or(&Value::Null)), None)),
            (Some("session/request_permission"), Some(id)) => Ok((Some(Event::Permission(self.permission(id, params))), None)),
            (Some(method), Some(id)) => {
                let error = json!({"code": -32601, "message": format!("method not supported: {method}")});
                Ok((None, Some(json!({"jsonrpc": "2.0", "id": id, "error": error}))))
            }
            (None, Some(id)) => {
                let Some(what) = id.as_u64().and_then(|id| self.pending.remove(&id)) else { return Ok((None, None)) };
                let failed = m.get("error").map(error_text);
                match (what, failed) {
                    (Pending::Hello, None) => {
                        // An empty list keeps the tools of goose's own settings
                        let new = self.request(Pending::Session, "session/new", json!({"cwd": PLACE, "mcpServers": []}));
                        Ok((None, Some(new)))
                    }
                    (Pending::Session, None) => {
                        let id = m.pointer("/result/sessionId").and_then(Value::as_str).ok_or("goose: sessionId")?;
                        self.session = Some(id.into());
                        Ok((Some(Event::Open), None))
                    }
                    (Pending::Hello | Pending::Session, Some(e)) => Err(format!("goose: {e}")),
                    (Pending::Prompt, failed) => {
                        self.asking = false;
                        let stopped = m.pointer("/result/stopReason").and_then(Value::as_str) == Some("cancelled");
                        Ok((Some(failed.map_or(Event::Ended(stopped), Event::Failed)), None))
                    }
                }
            }
            _ => Ok((None, None)),
        }
    }

    fn news(&mut self, u: &Value) -> Option<Event> {
        let s = |k: &str| u.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        match u.get("sessionUpdate")?.as_str()? {
            "agent_message_chunk" => u.pointer("/content/text").and_then(Value::as_str).map(|t| Event::Text(t.into())),
            "tool_call" => {
                self.tools.insert(s("toolCallId"), s("title"));
                Some(Event::Tool { id: s("toolCallId"), title: s("title") })
            }
            "tool_call_update" if s("status") == "failed" => Some(Event::ToolFailed(s("toolCallId"))),
            _ => None,
        }
    }

    fn permission(&self, id: &Value, params: &Value) -> Permission {
        let call = params.get("toolCall").unwrap_or(&Value::Null);
        let known = || self.tools.get(call.get("toolCallId")?.as_str()?).cloned();
        let title = call.get("title").and_then(Value::as_str).map(String::from).or_else(known);
        let arguments = match call.get("rawInput") {
            None | Some(Value::Null) => String::new(),
            Some(Value::Object(o)) if o.is_empty() => String::new(),
            Some(v) => v.to_string(),
        };
        let option = |kind: &str| {
            let all = params.get("options")?.as_array()?;
            Some(all.iter().find(|o| o.get("kind").and_then(Value::as_str) == Some(kind))?.get("optionId")?.as_str()?.to_string())
        };
        Permission {
            request: id.clone(),
            title: title.unwrap_or_else(|| tr("ett verktyg", "a tool").into()),
            arguments,
            once: option("allow_once"),
            deny: option("reject_once"),
        }
    }

    /// The message for a command, if there is anything to say.
    fn say(&mut self, c: Command) -> Option<Value> {
        match c {
            Command::Prompt(text) => {
                let session = self.session.clone()?;
                self.asking = true;
                Some(self.request(
                    Pending::Prompt,
                    "session/prompt",
                    json!({"sessionId": session, "prompt": [{"type": "text", "text": text}]}),
                ))
            }
            Command::Cancel => {
                let session = self.session.as_ref().filter(|_| self.asking)?;
                Some(json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": session}}))
            }
            Command::Answer(p, yes) => {
                // Without an answer to choose it is cancelled: a no
                let outcome = match if yes { p.once } else { p.deny } {
                    Some(id) => json!({"outcome": "selected", "optionId": id}),
                    None => json!({"outcome": "cancelled"}),
                };
                Some(json!({"jsonrpc": "2.0", "id": p.request, "result": {"outcome": outcome}}))
            }
        }
    }
}

fn error_text(e: &Value) -> String {
    let text = e.get("message").and_then(Value::as_str).unwrap_or("error");
    match e.get("data").filter(|d| !d.is_null()) {
        Some(d) => format!("{text}: {}", d.as_str().map_or_else(|| d.to_string(), String::from)),
        None => text.into(),
    }
}

/// Until there is nothing more to say. Returns why.
async fn talk(
    turn: u64,
    url: &str,
    secret: Result<String, String>,
    out: &mut Sender<(u64, Event)>,
    commands: &mut UnboundedReceiver<Command>,
) -> String {
    let gone = || tr("Kontakten med agenten bröts.", "The connection to the agent was lost.").to_string();
    let asleep = || {
        tr("Agenten svarar inte. Kör den? systemctl status ai-goose", "The agent does not answer. Is it running? systemctl status ai-goose")
            .to_string()
    };
    let secret = match secret {
        Ok(s) => s,
        Err(e) => return e,
    };
    let (Ok(mut request), Ok(secret)) = (url.into_client_request(), HeaderValue::from_str(&secret)) else { return asleep() };
    request.headers_mut().insert("X-Secret-Key", secret);
    let ws = match tokio::time::timeout(Duration::from_secs(10), connect_async(request)).await {
        Ok(Ok((ws, _))) => ws,
        Ok(Err(Error::Http(r))) if r.status().as_u16() == 401 => {
            return tr(
                "Agenten godtog inte nyckeln. Kör system/install-agent.sh som root.",
                "The agent refused the key. Run system/install-agent.sh as root.",
            )
            .into();
        }
        _ => return asleep(),
    };
    let (mut sink, mut incoming) = ws.split();
    let mut t = Talk::default();
    let mut send = Some(t.hello());
    loop {
        if let Some(m) = send.take()
            && sink.send(Ws::Text(m.to_string().into())).await.is_err()
        {
            return gone();
        }
        tokio::select! {
            m = incoming.next() => {
                let raw = match m {
                    Some(Ok(Ws::Text(raw))) => raw,
                    Some(Ok(Ws::Close(_)) | Err(_)) | None => return gone(),
                    Some(Ok(_)) => continue,
                };
                let Ok(m) = serde_json::from_str::<Value>(raw.as_str()) else { continue };
                match t.heard(&m) {
                    Ok((event, answer)) => {
                        send = answer;
                        if let Some(e) = event {
                            let _ = out.send((turn, e)).await;
                        }
                    }
                    Err(why) => return why,
                }
            }
            c = commands.recv() => match c {
                Some(c) => send = t.say(c),
                None => return gone(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opened() -> Talk {
        let mut t = Talk::default();
        let hello = t.hello();
        assert_eq!(hello.pointer("/params/clientCapabilities/fs/readTextFile"), Some(&json!(false)));
        let (_, new) = t.heard(&json!({"id": 1, "result": {}})).unwrap();
        assert_eq!(new.unwrap()["method"], "session/new");
        assert!(matches!(t.heard(&json!({"id": 2, "result": {"sessionId": "s"}})), Ok((Some(Event::Open), None))));
        t
    }

    #[test]
    fn a_conversation() {
        let mut t = opened();
        assert!(t.say(Command::Cancel).is_none());
        assert_eq!(t.say(Command::Prompt("Hej".into())).unwrap().pointer("/params/prompt/0/text"), Some(&json!("Hej")));
        assert_eq!(t.say(Command::Cancel).unwrap()["method"], "session/cancel");
        let news = |u: Value| json!({"method": "session/update", "params": {"update": u}});
        let text = news(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Svar"}}));
        assert!(matches!(t.heard(&text), Ok((Some(Event::Text(s)), None)) if s == "Svar"));
        assert!(matches!(t.heard(&json!({"id": 3, "result": {"stopReason": "end_turn"}})), Ok((Some(Event::Ended(false)), None))));
        assert!(t.say(Command::Cancel).is_none());
        // It may ask for files, but gets none
        let (event, answer) = t.heard(&json!({"id": "x", "method": "fs/read_text_file", "params": {"path": "/a"}})).unwrap();
        assert!(event.is_none() && answer.unwrap()["error"]["code"] == -32601);
        assert!(matches!(t.heard(&json!({"id": 77, "result": {}})), Ok((None, None))));
    }

    #[test]
    fn permissions() {
        let mut t = opened();
        t.tools.insert("t1".into(), "actions: restart service".into());
        let ask = json!({"id": 9, "method": "session/request_permission", "params": {
            "toolCall": {"toolCallId": "t1", "rawInput": {"unit": "cups"}},
            "options": [{"optionId": "a", "kind": "allow_once"}, {"optionId": "b", "kind": "allow_always"}, {"optionId": "n", "kind": "reject_once"}]}});
        let Ok((Some(Event::Permission(p)), None)) = t.heard(&ask) else { panic!() };
        assert_eq!((p.title.as_str(), p.arguments.as_str()), ("actions: restart service", r#"{"unit":"cups"}"#));
        assert_eq!(t.say(Command::Answer(p.clone(), true)).unwrap().pointer("/result/outcome/optionId"), Some(&json!("a")));
        assert_eq!(t.say(Command::Answer(p.clone(), false)).unwrap().pointer("/result/outcome/optionId"), Some(&json!("n")));
        let p = Permission { deny: None, ..p };
        assert_eq!(t.say(Command::Answer(p, false)).unwrap().pointer("/result/outcome/outcome"), Some(&json!("cancelled")));
    }

    #[test]
    fn why_it_did_not_work() {
        let mut t = Talk::default();
        t.hello();
        let e = t.heard(&json!({"id": 1, "error": {"message": "Internal error", "data": "no model"}}));
        assert_eq!(e.err().as_deref(), Some("goose: Internal error: no model"));
    }
}
