//! Gmail over SMTP (lettre, STARTTLS on smtp.gmail.com:587), authenticated with the
//! Gmail address and app password IMAP already uses. Gmail files SMTP-sent mail in
//! Sent itself, so the outbox skips its own IMAP APPEND for this provider.

use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Tokio1Executor};

use super::ses::{classify, envelope};
use super::{EmailSender, OutgoingEmail, SendError, SendResult, build_mime};

pub struct GmailSender {
    host: String,
    port: u16,
    username: String,
    password: String,
}

impl GmailSender {
    pub fn new(host: String, port: u16, username: String, password: String) -> Self {
        Self {
            host,
            port,
            username,
            password,
        }
    }

    fn transport(&self) -> Result<AsyncSmtpTransport<Tokio1Executor>, SendError> {
        Ok(
            AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&self.host)
                .map_err(|e| SendError::Config(format!("gmail smtp relay: {e}")))?
                .port(self.port)
                .credentials(Credentials::new(
                    self.username.clone(),
                    self.password.clone(),
                ))
                .build(),
        )
    }
}

#[async_trait::async_trait]
impl EmailSender for GmailSender {
    async fn send(&self, email: &OutgoingEmail) -> Result<SendResult, SendError> {
        let env = envelope(email)?;
        let raw = build_mime(email);
        let resp = self
            .transport()?
            .send_raw(&env, &raw)
            .await
            .map_err(|e| classify("gmail", &e))?;
        let provider_id = resp.message().collect::<Vec<_>>().join(" ");
        tracing::info!(provider = "gmail", %provider_id, "sent");
        Ok(SendResult {
            provider_id,
            message_id: email.message_id.clone(),
        })
    }

    fn saves_to_sent(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_to_sent_and_transport_builds() {
        let s = GmailSender::new(
            "smtp.gmail.com".into(),
            587,
            "u@gmail.com".into(),
            "pw".into(),
        );
        assert!(s.saves_to_sent());
        assert!(s.transport().is_ok());
    }
}
