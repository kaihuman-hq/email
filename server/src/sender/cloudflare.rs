//! Cloudflare Email Sending REST API. Stub — implemented by the sender session.

use super::{EmailSender, OutgoingEmail, SendError, SendResult};

pub struct CloudflareSender {
    pub account_id: String,
    api_token: String,
}

impl CloudflareSender {
    pub fn new(account_id: String, api_token: String) -> Self {
        Self {
            account_id,
            api_token,
        }
    }

    pub fn endpoint(&self) -> String {
        format!(
            "https://api.cloudflare.com/client/v4/accounts/{}/email/sending/send",
            self.account_id
        )
    }
}

#[async_trait::async_trait]
impl EmailSender for CloudflareSender {
    async fn send(&self, _email: &OutgoingEmail) -> Result<SendResult, SendError> {
        let _ = &self.api_token;
        Err(SendError::Config(
            "cloudflare sender not implemented".into(),
        ))
    }
}
