//! Resend REST API.

use serde_json::{Value, json};

use super::{
    EmailSender, OutgoingEmail, SendError, SendResult, b64, classify_failure, classify_status,
    http_client,
};

pub const ENDPOINT: &str = "https://api.resend.com/emails";

pub struct ResendSender {
    api_key: String,
    endpoint: String,
    client: reqwest::Client,
}

impl ResendSender {
    pub fn new(api_key: String) -> Self {
        Self {
            api_key,
            endpoint: ENDPOINT.into(),
            client: http_client(),
        }
    }

    /// Override the endpoint (tests).
    pub fn with_endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.endpoint = endpoint.into();
        self
    }
}

/// JSON request body for `POST /emails`.
pub fn request_body(e: &OutgoingEmail) -> Value {
    let from = if e.from_name.is_empty() {
        e.from.clone()
    } else {
        format!("{} <{}>", e.from_name.replace(['"', '<', '>'], ""), e.from)
    };
    let mut headers = serde_json::Map::new();
    headers.insert("Message-ID".into(), json!(e.message_id));
    if let Some(irt) = &e.in_reply_to {
        headers.insert("In-Reply-To".into(), json!(irt));
    }
    if !e.references.is_empty() {
        headers.insert("References".into(), json!(e.references.join(" ")));
    }
    let mut body = json!({
        "from": from,
        "to": e.to,
        "subject": e.subject,
        "text": e.text,
        "headers": headers,
    });
    let obj = body.as_object_mut().expect("object");
    if !e.cc.is_empty() {
        obj.insert("cc".into(), json!(e.cc));
    }
    if !e.bcc.is_empty() {
        obj.insert("bcc".into(), json!(e.bcc));
    }
    if let Some(html) = &e.html {
        obj.insert("html".into(), json!(html));
    }
    if !e.attachments.is_empty() {
        let atts: Vec<Value> = e
            .attachments
            .iter()
            .map(|a| {
                json!({
                    "filename": a.filename,
                    "content": b64::encode(&a.data),
                    "content_type": a.content_type,
                })
            })
            .collect();
        obj.insert("attachments".into(), Value::Array(atts));
    }
    body
}

#[async_trait::async_trait]
impl EmailSender for ResendSender {
    async fn send(&self, email: &OutgoingEmail) -> Result<SendResult, SendError> {
        let resp = self
            .client
            .post(&self.endpoint)
            .bearer_auth(&self.api_key)
            .json(&request_body(email))
            .send()
            .await
            .map_err(classify_failure)?;
        let status = resp.status().as_u16();
        let text = resp.text().await.map_err(classify_failure)?;
        if !(200..300).contains(&status) {
            return Err(classify_status(status, &text));
        }
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        let provider_id = v["id"].as_str().unwrap_or_default().to_string();
        tracing::info!(provider = "resend", %provider_id, "sent");
        Ok(SendResult {
            provider_id,
            message_id: email.message_id.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sender::Attachment;
    use crate::sender::testutil::{mock_server, sample};

    #[test]
    fn body_shape() {
        let mut e = sample();
        e.bcc = vec!["b@x.com".into()];
        e.attachments = vec![Attachment {
            filename: "a.txt".into(),
            content_type: "text/plain".into(),
            data: b"foo".to_vec(),
        }];
        let b = request_body(&e);
        assert_eq!(b["from"], "Me <me@domain-a.com>");
        assert_eq!(b["bcc"][0], "b@x.com");
        assert_eq!(b["headers"]["Message-ID"], "<abc@domain-a.com>");
        assert_eq!(b["headers"]["In-Reply-To"], "<parent@x.com>");
        assert_eq!(b["headers"]["References"], "<root@x.com> <parent@x.com>");
        assert_eq!(b["attachments"][0]["content"], "Zm9v");
    }

    #[tokio::test]
    async fn http_mapping() {
        for (status, body, want) in [
            (200, r#"{"id":"r1"}"#, "ok"),
            (429, "{}", "transient"),
            (500, "{}", "transient"),
            (422, "{}", "permanent"),
        ] {
            let (base, hits) = mock_server(status, body).await;
            let s = ResendSender::new("key".into()).with_endpoint(format!("{base}/emails"));
            match (want, s.send(&sample()).await) {
                ("ok", Ok(r)) => assert_eq!(r.provider_id, "r1"),
                ("transient", Err(SendError::Transient(_))) => {}
                ("permanent", Err(SendError::Permanent(_))) => {}
                (w, r) => panic!("status {status}: want {w}, got {r:?}"),
            }
            let hit = hits.lock().unwrap().pop().unwrap();
            assert_eq!(hit.1.as_deref(), Some("Bearer key"));
        }
    }
}
