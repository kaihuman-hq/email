//! AWS SES over SMTP (lettre, STARTTLS). Stub — implemented by the sender session.

use super::{EmailSender, OutgoingEmail, SendError, SendResult};

pub struct SesSender {
    pub host: String,
    pub port: u16,
    username: String,
    password: String,
}

impl SesSender {
    pub fn new(host: String, port: u16, username: String, password: String) -> Self {
        Self {
            host,
            port,
            username,
            password,
        }
    }
}

#[async_trait::async_trait]
impl EmailSender for SesSender {
    async fn send(&self, _email: &OutgoingEmail) -> Result<SendResult, SendError> {
        let _ = (&self.username, &self.password);
        Err(SendError::Config("ses sender not implemented".into()))
    }
}
