//! Software WebAuthn authenticator (ES256, attestation `none`) for route tests: builds the
//! JSON a browser would post to `/auth/passkey/*` and `/auth/stepup/*`.

use ciborium::Value;
use email_server::push::{b64url_decode, b64url_encode};
use ring::digest::{SHA256, digest};
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair};
use serde_json::{Value as Json, json};

pub const UP: u8 = 0x01;
pub const UV: u8 = 0x04;
const AT: u8 = 0x40;

pub struct Soft {
    key: EcdsaKeyPair,
    pub cred_id: Vec<u8>,
    pub count: u32,
    pub flags: u8,
    pub origin: String,
    pub rp_id: String,
    pub user_handle: Option<Vec<u8>>,
}

fn int(i: i64) -> Value {
    Value::Integer(i.into())
}

fn cbor(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    ciborium::into_writer(v, &mut out).unwrap();
    out
}

impl Soft {
    /// For `base` = `scheme://host[:port]`.
    pub fn new(base: &str, rp_id: &str) -> Self {
        let rng = SystemRandom::new();
        let pk8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
        let key =
            EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pk8.as_ref(), &rng).unwrap();
        let mut cred_id = [0u8; 16];
        ring::rand::SecureRandom::fill(&rng, &mut cred_id).unwrap();
        Soft {
            key,
            cred_id: cred_id.to_vec(),
            count: 0,
            flags: UP | UV,
            origin: base.trim_end_matches('/').to_string(),
            rp_id: rp_id.to_string(),
            user_handle: None,
        }
    }

    fn cose(&self) -> Vec<u8> {
        let p = self.key.public_key().as_ref();
        cbor(&Value::Map(vec![
            (int(1), int(2)),
            (int(3), int(-7)),
            (int(-1), int(1)),
            (int(-2), Value::Bytes(p[1..33].to_vec())),
            (int(-3), Value::Bytes(p[33..65].to_vec())),
        ]))
    }

    fn auth_data(&self, attested: bool) -> Vec<u8> {
        let mut b = digest(&SHA256, self.rp_id.as_bytes()).as_ref().to_vec();
        b.push(self.flags | if attested { AT } else { 0 });
        b.extend_from_slice(&self.count.to_be_bytes());
        if attested {
            b.extend_from_slice(&[0; 16]);
            b.extend_from_slice(&(self.cred_id.len() as u16).to_be_bytes());
            b.extend_from_slice(&self.cred_id);
            b.extend_from_slice(&self.cose());
        }
        b
    }

    fn client_data(&self, typ: &str, challenge: &str) -> Vec<u8> {
        json!({"type": typ, "challenge": challenge, "origin": self.origin, "crossOrigin": false})
            .to_string()
            .into_bytes()
    }

    /// `navigator.credentials.create` result for start `options`, as finish JSON.
    pub fn create(&mut self, options: &Json) -> Json {
        let chal = options["challenge"].as_str().unwrap();
        if let Some(h) = options["user"]["id"].as_str() {
            self.user_handle = b64url_decode(h);
        }
        let att = cbor(&Value::Map(vec![
            (Value::Text("fmt".into()), Value::Text("none".into())),
            (Value::Text("attStmt".into()), Value::Map(vec![])),
            (
                Value::Text("authData".into()),
                Value::Bytes(self.auth_data(true)),
            ),
        ]));
        let id = b64url_encode(&self.cred_id);
        json!({
            "id": id, "rawId": id, "type": "public-key",
            "response": {
                "clientDataJSON": b64url_encode(&self.client_data("webauthn.create", chal)),
                "attestationObject": b64url_encode(&att),
            },
        })
    }

    /// `navigator.credentials.get` result for start `options`, as finish JSON.
    pub fn get(&mut self, options: &Json) -> Json {
        self.count += 1;
        let chal = options["challenge"].as_str().unwrap();
        let cd = self.client_data("webauthn.get", chal);
        let ad = self.auth_data(false);
        let mut msg = ad.clone();
        msg.extend_from_slice(digest(&SHA256, &cd).as_ref());
        let sig = self.key.sign(&SystemRandom::new(), &msg).unwrap();
        let id = b64url_encode(&self.cred_id);
        json!({
            "id": id, "rawId": id, "type": "public-key",
            "response": {
                "clientDataJSON": b64url_encode(&cd),
                "authenticatorData": b64url_encode(&ad),
                "signature": b64url_encode(sig.as_ref()),
                "userHandle": self.user_handle.as_deref().map(b64url_encode),
            },
        })
    }
}
