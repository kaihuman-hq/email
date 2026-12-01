//! AWS SES over SMTP (lettre, STARTTLS, usually port 587). Sends the raw
//! `build_mime` bytes; the envelope carries from + to + cc + bcc.

use lettre::address::Envelope;
use lettre::transport::smtp::Error as SmtpError;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{Address, AsyncSmtpTransport, AsyncTransport, Tokio1Executor};

use super::{EmailSender, OutgoingEmail, SendError, SendResult, build_mime};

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

    fn transport(&self) -> Result<AsyncSmtpTransport<Tokio1Executor>, SendError> {
        Ok(
            AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&self.host)
                .map_err(|e| SendError::Config(format!("ses smtp relay: {e}")))?
                .port(self.port)
                .credentials(Credentials::new(
                    self.username.clone(),
                    self.password.clone(),
                ))
                .build(),
        )
    }
}

/// SMTP envelope: sender + every to/cc/bcc recipient.
pub fn envelope(e: &OutgoingEmail) -> Result<Envelope, SendError> {
    let parse = |s: &str| {
        s.trim()
            .parse::<Address>()
            .map_err(|err| SendError::Permanent(format!("invalid address `{s}`: {err}")))
    };
    let rcpts =
        e.to.iter()
            .chain(&e.cc)
            .chain(&e.bcc)
            .map(|a| parse(a))
            .collect::<Result<Vec<_>, _>>()?;
    Envelope::new(Some(parse(&e.from)?), rcpts)
        .map_err(|err| SendError::Permanent(format!("envelope: {err}")))
}

/// SMTP 4xx (and I/O errors) are transient; 5xx replies are permanent.
pub fn classify(name: &str, e: &SmtpError) -> SendError {
    if e.is_permanent() {
        SendError::Permanent(format!("{name} smtp: {e}"))
    } else {
        SendError::Transient(format!("{name} smtp: {e}"))
    }
}

#[async_trait::async_trait]
impl EmailSender for SesSender {
    async fn send(&self, email: &OutgoingEmail) -> Result<SendResult, SendError> {
        let env = envelope(email)?;
        let raw = build_mime(email);
        let resp = self
            .transport()?
            .send_raw(&env, &raw)
            .await
            .map_err(|e| classify("ses", &e))?;
        let provider_id = resp.message().collect::<Vec<_>>().join(" ");
        tracing::info!(provider = "ses", %provider_id, "sent");
        Ok(SendResult {
            provider_id,
            message_id: email.message_id.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sender::testutil::sample;

    #[test]
    fn envelope_includes_bcc() {
        let mut e = sample();
        e.cc = vec!["c@x.com".into()];
        e.bcc = vec!["b@x.com".into()];
        let env = envelope(&e).unwrap();
        let to: Vec<String> = env.to().iter().map(ToString::to_string).collect();
        assert_eq!(to, ["you@x.com", "c@x.com", "b@x.com"]);
        assert_eq!(env.from().unwrap().to_string(), "me@domain-a.com");
    }

    #[test]
    fn bad_address_is_permanent() {
        let mut e = sample();
        e.to = vec!["not an address".into()];
        assert!(matches!(envelope(&e), Err(SendError::Permanent(_))));
    }
}
