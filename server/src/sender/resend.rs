//! Resend REST API. Stub — implemented by the sender session.

use super::{EmailSender, OutgoingEmail, SendError, SendResult};

pub const ENDPOINT: &str = "https://api.resend.com/emails";

pub struct ResendSender {
    api_key: String,
}

impl ResendSender {
    pub fn new(api_key: String) -> Self {
        Self { api_key }
    }
}

#[async_trait::async_trait]
impl EmailSender for ResendSender {
    async fn send(&self, _email: &OutgoingEmail) -> Result<SendResult, SendError> {
        let _ = &self.api_key;
        Err(SendError::Config("resend sender not implemented".into()))
    }
}
