use crate::{DomainError, Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveEvent {
    pub event: String,
    pub data: Value,
}
/// Dropping this stream closes this receiver only. Credentials remain owned by
/// the caller. The server periodically ends streams to revalidate/refresh login.
pub struct LiveSession {
    response: reqwest::Response,
    buffer: Vec<u8>,
}
impl LiveSession {
    pub(crate) fn new(response: reqwest::Response) -> Self {
        Self {
            response,
            buffer: Vec::new(),
        }
    }
    pub async fn next_event(&mut self) -> Result<Option<LiveEvent>> {
        loop {
            if let Some(end) = self.buffer.windows(2).position(|w| w == b"\n\n") {
                let frame: Vec<_> = self.buffer.drain(..end + 2).collect();
                if let Some(event) = decode(&frame)? {
                    return Ok(Some(event));
                }
                continue;
            }
            let Some(chunk) = self.response.chunk().await? else {
                return Ok(None);
            };
            if self.buffer.len() + chunk.len() > 65536 {
                return Err(protocol_error());
            }
            self.buffer.extend_from_slice(&chunk);
        }
    }
}
fn protocol_error() -> Error {
    Error::Api(DomainError::invalid(
        "The live event stream was malformed. Reconnect and refetch the view.",
    ))
}
fn decode(bytes: &[u8]) -> Result<Option<LiveEvent>> {
    let text = std::str::from_utf8(bytes).map_err(|_| protocol_error())?;
    let mut event = "message";
    let mut data = Vec::new();
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("event:") {
            event = value.trim();
        }
        if let Some(value) = line.strip_prefix("data:") {
            data.push(value.strip_prefix(' ').unwrap_or(value));
        }
    }
    if data.is_empty() {
        return Ok(None);
    }
    Ok(Some(LiveEvent {
        event: event.into(),
        data: serde_json::from_str(&data.join("\n")).map_err(|_| protocol_error())?,
    }))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn comments_and_multiline_events() {
        assert!(decode(b": keepalive\n\n").unwrap().is_none());
        let event = decode(b"event: ready\ndata: {\ndata: \"session_id\":\"recv_1\"}\n\n")
            .unwrap()
            .unwrap();
        assert_eq!(event.event, "ready");
        assert_eq!(event.data["session_id"], "recv_1");
        assert!(decode(b"event: refresh\ndata: invalid\n\n").is_err());
    }
}
