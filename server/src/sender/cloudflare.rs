//! Cloudflare Email Sending REST API.
//!
//! Note: `Message-ID` is platform-controlled by Cloudflare and rejected in `headers`
//! (`E_HEADER_NOT_ALLOWED`), so only `In-Reply-To`/`References` are passed. The
//! archived Sent copy keeps our local Message-ID; threading is by References.

use serde_json::{Value, json};

use super::{
    EmailSender, OutgoingEmail, SendError, SendResult, b64, classify_failure, classify_status,
    http_client,
};

pub struct CloudflareSender {
    pub account_id: String,
    api_token: String,
    base: String,
    client: reqwest::Client,
}

impl CloudflareSender {
    pub fn new(account_id: String, api_token: String) -> Self {
        Self {
            account_id,
            api_token,
            base: "https://api.cloudflare.com".into(),
            client: http_client(),
        }
    }

    /// Override the API origin (tests).
    pub fn with_base(mut self, base: impl Into<String>) -> Self {
        self.base = base.into();
        self
    }

    pub fn endpoint(&self) -> String {
        format!(
            "{}/client/v4/accounts/{}/email/sending/send",
            self.base.trim_end_matches('/'),
            self.account_id
        )
    }
}

/// JSON request body for the send endpoint.
pub fn request_body(e: &OutgoingEmail) -> Value {
    let mut headers = serde_json::Map::new();
    if let Some(irt) = &e.in_reply_to {
        headers.insert("In-Reply-To".into(), json!(irt));
    }
    if !e.references.is_empty() {
        headers.insert("References".into(), json!(e.references.join(" ")));
    }
    let mut body = json!({
        "from": { "address": e.from, "name": e.from_name },
        "to": e.to,
        "subject": e.subject,
        "text": e.text,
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
    if !headers.is_empty() {
        obj.insert("headers".into(), Value::Object(headers));
    }
    if !e.attachments.is_empty() {
        let atts: Vec<Value> = e
            .attachments
            .iter()
            .map(|a| {
                json!({
                    "content": b64::encode(&a.data),
                    "filename": a.filename,
                    "type": a.content_type,
                    "disposition": "attachment",
                })
            })
            .collect();
        obj.insert("attachments".into(), Value::Array(atts));
    }
    body
}

#[async_trait::async_trait]
impl EmailSender for CloudflareSender {
    async fn send(&self, email: &OutgoingEmail) -> Result<SendResult, SendError> {
        let resp = self
            .client
            .post(self.endpoint())
            .bearer_auth(&self.api_token)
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
        if v.get("success").and_then(Value::as_bool) == Some(false) {
            return Err(SendError::Permanent(format!("cloudflare: {text}")));
        }
        let provider_id = v["result"]["message_id"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        tracing::info!(provider = "cloudflare", %provider_id, "sent");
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
        e.cc = vec!["c@x.com".into()];
        e.bcc = vec!["b@x.com".into()];
        e.html = Some("<p>hi</p>".into());
        e.attachments = vec![Attachment {
            filename: "a.txt".into(),
            content_type: "text/plain".into(),
            data: b"foo".to_vec(),
        }];
        let b = request_body(&e);
        assert_eq!(b["from"]["address"], "me@domain-a.com");
        assert_eq!(b["to"][0], "you@x.com");
        assert_eq!(b["bcc"][0], "b@x.com");
        assert_eq!(b["html"], "<p>hi</p>");
        assert_eq!(b["headers"]["In-Reply-To"], "<parent@x.com>");
        assert_eq!(b["headers"]["References"], "<root@x.com> <parent@x.com>");
        assert!(b["headers"].get("Message-ID").is_none());
        assert_eq!(b["attachments"][0]["content"], "Zm9v");
        assert_eq!(b["attachments"][0]["filename"], "a.txt");
    }

    #[tokio::test]
    async fn http_mapping() {
        for (status, body, want) in [
            (
                200,
                r#"{"success":true,"result":{"message_id":"<m1>"}}"#,
                "ok",
            ),
            (429, "{}", "transient"),
            (503, "{}", "transient"),
            (400, "{}", "permanent"),
            (403, "{}", "permanent"),
        ] {
            let (base, hits) = mock_server(status, body).await;
            let s = CloudflareSender::new("acc".into(), "tok".into()).with_base(base);
            let r = s.send(&sample()).await;
            match (want, r) {
                ("ok", Ok(r)) => assert_eq!(r.provider_id, "<m1>"),
                ("transient", Err(SendError::Transient(_))) => {}
                ("permanent", Err(SendError::Permanent(_))) => {}
                (w, r) => panic!("status {status}: want {w}, got {r:?}"),
            }
            let hit = hits.lock().unwrap().pop().unwrap();
            assert_eq!(hit.0, "/client/v4/accounts/acc/email/sending/send");
            assert_eq!(hit.1.as_deref(), Some("Bearer tok"));
        }
    }
}
