//! WebAuthn verifier (round 3, A6, D7 fallback): own code on `ring` + `ciborium`.
//! Supports ES256 (COSE EC2 / P-256, alg -7) and RS256 (COSE RSA, alg -257, n >= 2048 bit),
//! attestation `none` (any `attStmt` is ignored), user verification required.
//! Pure: no DB, no clock. Challenges are matched by the caller ([`client_challenge`] then
//! a single-use lookup), the expected value is passed back in for the full check.

use ciborium::Value;
use ring::digest::{SHA256, digest};
use ring::signature::{
    ECDSA_P256_SHA256_ASN1, RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents, UnparsedPublicKey,
};
use serde::Deserialize;

use crate::push::b64url_encode;

pub const ALG_ES256: i64 = -7;
pub const ALG_RS256: i64 = -257;

const FLAG_UP: u8 = 0x01;
const FLAG_UV: u8 = 0x04;
const FLAG_AT: u8 = 0x40;
/// Longest credential id WebAuthn allows.
const MAX_CRED_ID: usize = 1023;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("clientDataJSON malformed")]
    ClientData,
    #[error("wrong ceremony type")]
    Type,
    #[error("challenge mismatch")]
    Challenge,
    #[error("origin mismatch")]
    Origin,
    #[error("cross-origin ceremony")]
    CrossOrigin,
    #[error("attestationObject malformed")]
    Attestation,
    #[error("authenticatorData malformed")]
    AuthData,
    #[error("RP ID hash mismatch")]
    RpIdHash,
    #[error("user presence missing")]
    UserPresence,
    #[error("user verification missing")]
    UserVerification,
    #[error("no attested credential")]
    NoCredential,
    #[error("unsupported public key")]
    Key,
    #[error("bad signature")]
    Signature,
    #[error("signature counter went backwards")]
    SignCount,
    #[error("user handle mismatch")]
    UserHandle,
}

/// The relying party, derived from `server.base_url` (D10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rp {
    /// Host name (no port).
    pub id: String,
    /// `scheme://host[:port]`, default port dropped.
    pub origin: String,
}

impl Rp {
    pub fn from_base_url(base_url: &str) -> Option<Self> {
        let (scheme, rest) = base_url.trim().split_once("://")?;
        let scheme = scheme.to_ascii_lowercase();
        if !matches!(scheme.as_str(), "https" | "http") {
            return None;
        }
        let authority = rest.split(['/', '?', '#']).next()?.to_ascii_lowercase();
        if authority.is_empty() || authority.contains('@') {
            return None;
        }
        let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
            let (h, after) = v6.split_once(']')?;
            (format!("[{h}]"), after.strip_prefix(':'))
        } else {
            match authority.split_once(':') {
                Some((h, p)) => (h.to_string(), Some(p)),
                None => (authority.clone(), None),
            }
        };
        let default_port = if scheme == "https" { "443" } else { "80" };
        let origin = match port {
            Some(p) if p != default_port && !p.is_empty() => format!("{scheme}://{host}:{p}"),
            _ => format!("{scheme}://{host}"),
        };
        Some(Rp { id: host, origin })
    }
}

/// Passkey registration is allowed only on https, or on loopback http for development (D10).
pub fn register_allowed(base_url: &str) -> bool {
    base_url.trim().to_ascii_lowercase().starts_with("https://")
        || crate::web::session::is_loopback_http(base_url)
}

#[derive(Deserialize)]
struct ClientData {
    #[serde(rename = "type")]
    typ: String,
    challenge: String,
    origin: String,
    #[serde(rename = "crossOrigin", default)]
    cross_origin: Option<bool>,
}

fn parse_client_data(json: &[u8]) -> Result<ClientData, Error> {
    serde_json::from_slice(json).map_err(|_| Error::ClientData)
}

/// The challenge a clientDataJSON claims (b64url), for the single-use lookup.
pub fn client_challenge(client_data_json: &[u8]) -> Result<String, Error> {
    Ok(parse_client_data(client_data_json)?.challenge)
}

fn check_client_data(json: &[u8], typ: &str, challenge: &str, rp: &Rp) -> Result<(), Error> {
    let cd = parse_client_data(json)?;
    if cd.typ != typ {
        return Err(Error::Type);
    }
    if cd.challenge.trim_end_matches('=') != challenge || challenge.is_empty() {
        return Err(Error::Challenge);
    }
    if cd.origin != rp.origin {
        return Err(Error::Origin);
    }
    if cd.cross_origin == Some(true) {
        return Err(Error::CrossOrigin);
    }
    Ok(())
}

/// Parsed authenticator data.
#[derive(Debug)]
struct AuthData<'a> {
    rp_id_hash: &'a [u8],
    flags: u8,
    sign_count: u32,
    /// `(credential id, COSE key bytes)` when the AT flag is set.
    attested: Option<(&'a [u8], &'a [u8])>,
}

fn parse_auth_data(b: &[u8]) -> Result<AuthData<'_>, Error> {
    if b.len() < 37 {
        return Err(Error::AuthData);
    }
    let flags = b[32];
    let sign_count = u32::from_be_bytes([b[33], b[34], b[35], b[36]]);
    let attested = if flags & FLAG_AT != 0 {
        let rest = &b[37..];
        if rest.len() < 18 {
            return Err(Error::AuthData);
        }
        let len = usize::from(u16::from_be_bytes([rest[16], rest[17]]));
        let rest = &rest[18..];
        if len == 0 || len > MAX_CRED_ID || rest.len() < len {
            return Err(Error::AuthData);
        }
        let (cred_id, mut key_and_ext) = rest.split_at(len);
        let before = key_and_ext.len();
        let _: Value = ciborium::from_reader(&mut key_and_ext).map_err(|_| Error::AuthData)?;
        let used = before - key_and_ext.len();
        Some((cred_id, &rest[len..len + used]))
    } else {
        None
    };
    Ok(AuthData {
        rp_id_hash: &b[..32],
        flags,
        sign_count,
        attested,
    })
}

fn check_flags_and_rp(ad: &AuthData<'_>, rp: &Rp) -> Result<(), Error> {
    if ad.rp_id_hash != digest(&SHA256, rp.id.as_bytes()).as_ref() {
        return Err(Error::RpIdHash);
    }
    if ad.flags & FLAG_UP == 0 {
        return Err(Error::UserPresence);
    }
    if ad.flags & FLAG_UV == 0 {
        return Err(Error::UserVerification);
    }
    Ok(())
}

/// A public key ready for `ring`.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PublicKey {
    /// SEC1 uncompressed point `04 || x || y`.
    Es256(Vec<u8>),
    Rs256 {
        n: Vec<u8>,
        e: Vec<u8>,
    },
}

fn int_key(v: &Value) -> Option<i128> {
    v.as_integer().map(i128::from)
}

fn cose_get(map: &[(Value, Value)], key: i128) -> Option<&Value> {
    map.iter()
        .find(|(k, _)| int_key(k) == Some(key))
        .map(|(_, v)| v)
}

fn cose_int(map: &[(Value, Value)], key: i128) -> Option<i128> {
    cose_get(map, key).and_then(int_key)
}

fn cose_bytes(map: &[(Value, Value)], key: i128) -> Option<&[u8]> {
    cose_get(map, key)
        .and_then(Value::as_bytes)
        .map(Vec::as_slice)
}

/// Parse a COSE_Key; returns `(alg, key)`. Only EC2/P-256/ES256 and RSA/RS256 (n >= 2048 bit).
fn parse_cose(bytes: &[u8]) -> Result<(i64, PublicKey), Error> {
    let v: Value = ciborium::from_reader(bytes).map_err(|_| Error::Key)?;
    let map = v.as_map().ok_or(Error::Key)?;
    let kty = cose_int(map, 1).ok_or(Error::Key)?;
    let alg = cose_int(map, 3).ok_or(Error::Key)?;
    match (kty, alg) {
        (2, a) if a == i128::from(ALG_ES256) => {
            let crv = cose_int(map, -1).ok_or(Error::Key)?;
            let x = cose_bytes(map, -2).ok_or(Error::Key)?;
            let y = cose_bytes(map, -3).ok_or(Error::Key)?;
            if crv != 1 || x.len() != 32 || y.len() != 32 {
                return Err(Error::Key);
            }
            let mut p = Vec::with_capacity(65);
            p.push(4);
            p.extend_from_slice(x);
            p.extend_from_slice(y);
            Ok((ALG_ES256, PublicKey::Es256(p)))
        }
        (3, a) if a == i128::from(ALG_RS256) => {
            let n = cose_bytes(map, -1).ok_or(Error::Key)?;
            let e = cose_bytes(map, -2).ok_or(Error::Key)?;
            let n: Vec<u8> = n.iter().copied().skip_while(|b| *b == 0).collect();
            // Empty or all-zero `n` is no key (and would underflow the bit count).
            let Some(first) = n.first() else {
                return Err(Error::Key);
            };
            let bits = n
                .len()
                .checked_mul(8)
                .and_then(|b| b.checked_sub(first.leading_zeros() as usize))
                .ok_or(Error::Key)?;
            if bits < 2048 || e.is_empty() {
                return Err(Error::Key);
            }
            Ok((ALG_RS256, PublicKey::Rs256 { n, e: e.to_vec() }))
        }
        _ => Err(Error::Key),
    }
}

fn verify_sig(key: &PublicKey, msg: &[u8], sig: &[u8]) -> Result<(), Error> {
    match key {
        PublicKey::Es256(p) => UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, p)
            .verify(msg, sig)
            .map_err(|_| Error::Signature),
        PublicKey::Rs256 { n, e } => RsaPublicKeyComponents { n, e }
            .verify(&RSA_PKCS1_2048_8192_SHA256, msg, sig)
            .map_err(|_| Error::Signature),
    }
}

/// A credential accepted at registration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewCredential {
    /// b64url, no padding (the `passkeys.cred_id` key).
    pub cred_id: String,
    /// COSE_Key bytes as sent by the authenticator.
    pub public_key: Vec<u8>,
    pub alg: i64,
    pub sign_count: u32,
}

/// Verify a registration (`navigator.credentials.create`) response.
pub fn verify_registration(
    rp: &Rp,
    challenge: &str,
    client_data_json: &[u8],
    attestation_object: &[u8],
) -> Result<NewCredential, Error> {
    check_client_data(client_data_json, "webauthn.create", challenge, rp)?;
    let att: Value = ciborium::from_reader(attestation_object).map_err(|_| Error::Attestation)?;
    let auth_data = att
        .as_map()
        .and_then(|m| {
            m.iter()
                .find(|(k, _)| k.as_text() == Some("authData"))
                .map(|(_, v)| v)
        })
        .and_then(Value::as_bytes)
        .ok_or(Error::Attestation)?;
    let ad = parse_auth_data(auth_data)?;
    check_flags_and_rp(&ad, rp)?;
    let (cred_id, cose) = ad.attested.ok_or(Error::NoCredential)?;
    let (alg, _) = parse_cose(cose)?;
    Ok(NewCredential {
        cred_id: b64url_encode(cred_id),
        public_key: cose.to_vec(),
        alg,
        sign_count: ad.sign_count,
    })
}

/// What the server knows about a stored credential.
#[derive(Debug, Clone, Copy)]
pub struct Stored<'a> {
    pub public_key: &'a [u8],
    pub sign_count: u32,
}

/// One assertion (`navigator.credentials.get`) response, decoded from b64url.
#[derive(Debug, Clone, Copy)]
pub struct Assertion<'a> {
    pub client_data_json: &'a [u8],
    pub authenticator_data: &'a [u8],
    pub signature: &'a [u8],
    /// `response.userHandle`, when the authenticator sent one.
    pub user_handle: Option<&'a [u8]>,
}

/// Verify an assertion; returns the new signature counter to store.
/// Counter rule: when the stored or the new value is non-zero, the new one must be larger.
pub fn verify_assertion(
    rp: &Rp,
    challenge: &str,
    user_handle: &[u8],
    stored: Stored<'_>,
    a: Assertion<'_>,
) -> Result<u32, Error> {
    check_client_data(a.client_data_json, "webauthn.get", challenge, rp)?;
    let ad = parse_auth_data(a.authenticator_data)?;
    check_flags_and_rp(&ad, rp)?;
    if a.user_handle.is_some_and(|h| h != user_handle) {
        return Err(Error::UserHandle);
    }
    let (_, key) = parse_cose(stored.public_key)?;
    let mut msg = a.authenticator_data.to_vec();
    msg.extend_from_slice(digest(&SHA256, a.client_data_json).as_ref());
    verify_sig(&key, &msg, a.signature)?;
    if (stored.sign_count != 0 || ad.sign_count != 0) && ad.sign_count <= stored.sign_count {
        return Err(Error::SignCount);
    }
    Ok(ad.sign_count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::push::b64url_decode;
    use ring::rand::SystemRandom;
    use ring::signature::{
        ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair, RSA_PKCS1_SHA256, RsaKeyPair,
    };

    const BASE: &str = "https://mail.example.test";
    const CHAL: &str = "Y2hhbGxlbmdlLWNoYWxsZW5nZS1jaGFsbGVuZ2UtMzI";
    const HANDLE: &[u8] = b"0123456789abcdef";

    /// 2048-bit RSA test key (PKCS#8 DER, base64), only for RS256 tests.
    const RSA_PKCS8: &str = include_str!("testdata/rsa2048.pk8.b64");

    fn rp() -> Rp {
        Rp::from_base_url(BASE).unwrap()
    }

    fn cbor(v: &Value) -> Vec<u8> {
        let mut out = Vec::new();
        ciborium::into_writer(v, &mut out).unwrap();
        out
    }

    fn int(i: i64) -> Value {
        Value::Integer(i.into())
    }

    enum Key {
        Ec(EcdsaKeyPair),
        Rsa(RsaKeyPair),
    }

    /// Minimal software authenticator.
    struct Soft {
        key: Key,
        cred_id: Vec<u8>,
        count: u32,
    }

    impl Soft {
        fn ec() -> Self {
            let rng = SystemRandom::new();
            let pk8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
            let kp = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pk8.as_ref(), &rng)
                .unwrap();
            Soft {
                key: Key::Ec(kp),
                cred_id: vec![7; 16],
                count: 0,
            }
        }

        fn rsa() -> Self {
            let der = b64url_decode(&RSA_PKCS8.replace(['\n', '\r'], "")).unwrap();
            Soft {
                key: Key::Rsa(RsaKeyPair::from_pkcs8(&der).unwrap()),
                cred_id: vec![9; 20],
                count: 0,
            }
        }

        fn cose(&self) -> Vec<u8> {
            match &self.key {
                Key::Ec(kp) => {
                    let p = kp.public_key().as_ref();
                    cbor(&Value::Map(vec![
                        (int(1), int(2)),
                        (int(3), int(-7)),
                        (int(-1), int(1)),
                        (int(-2), Value::Bytes(p[1..33].to_vec())),
                        (int(-3), Value::Bytes(p[33..65].to_vec())),
                    ]))
                }
                Key::Rsa(kp) => {
                    let c: RsaPublicKeyComponents<Vec<u8>> = kp.public().into();
                    cbor(&Value::Map(vec![
                        (int(1), int(3)),
                        (int(3), int(-257)),
                        (int(-1), Value::Bytes(c.n)),
                        (int(-2), Value::Bytes(c.e)),
                    ]))
                }
            }
        }

        fn auth_data(&self, rp_id: &str, flags: u8, attested: bool) -> Vec<u8> {
            let mut b = digest(&SHA256, rp_id.as_bytes()).as_ref().to_vec();
            b.push(flags | if attested { FLAG_AT } else { 0 });
            b.extend_from_slice(&self.count.to_be_bytes());
            if attested {
                b.extend_from_slice(&[0; 16]);
                b.extend_from_slice(&(self.cred_id.len() as u16).to_be_bytes());
                b.extend_from_slice(&self.cred_id);
                b.extend_from_slice(&self.cose());
            }
            b
        }

        fn sign(&self, msg: &[u8]) -> Vec<u8> {
            let rng = SystemRandom::new();
            match &self.key {
                Key::Ec(kp) => kp.sign(&rng, msg).unwrap().as_ref().to_vec(),
                Key::Rsa(kp) => {
                    let mut sig = vec![0; kp.public().modulus_len()];
                    kp.sign(&RSA_PKCS1_SHA256, &rng, msg, &mut sig).unwrap();
                    sig
                }
            }
        }
    }

    fn client_data(typ: &str, chal: &str, origin: &str) -> Vec<u8> {
        format!(
            r#"{{"type":"{typ}","challenge":"{chal}","origin":"{origin}","crossOrigin":false}}"#
        )
        .into_bytes()
    }

    fn attestation(auth_data: Vec<u8>) -> Vec<u8> {
        cbor(&Value::Map(vec![
            (Value::Text("fmt".into()), Value::Text("none".into())),
            (Value::Text("attStmt".into()), Value::Map(vec![])),
            (Value::Text("authData".into()), Value::Bytes(auth_data)),
        ]))
    }

    fn register(s: &Soft) -> NewCredential {
        let cd = client_data("webauthn.create", CHAL, &rp().origin);
        let att = attestation(s.auth_data(&rp().id, FLAG_UP | FLAG_UV, true));
        verify_registration(&rp(), CHAL, &cd, &att).unwrap()
    }

    struct Signed {
        cd: Vec<u8>,
        ad: Vec<u8>,
        sig: Vec<u8>,
    }

    fn assert_with(s: &Soft, cd: Vec<u8>, rp_id: &str, flags: u8) -> Signed {
        let ad = s.auth_data(rp_id, flags, false);
        let mut msg = ad.clone();
        msg.extend_from_slice(digest(&SHA256, &cd).as_ref());
        let sig = s.sign(&msg);
        Signed { cd, ad, sig }
    }

    fn login_ok(s: &Soft) -> Signed {
        let cd = client_data("webauthn.get", CHAL, &rp().origin);
        assert_with(s, cd, &rp().id, FLAG_UP | FLAG_UV)
    }

    fn check(cred: &NewCredential, stored_count: u32, sg: &Signed) -> Result<u32, Error> {
        verify_assertion(
            &rp(),
            CHAL,
            HANDLE,
            Stored {
                public_key: &cred.public_key,
                sign_count: stored_count,
            },
            Assertion {
                client_data_json: &sg.cd,
                authenticator_data: &sg.ad,
                signature: &sg.sig,
                user_handle: Some(HANDLE),
            },
        )
    }

    #[test]
    fn rp_from_base_url() {
        let r = Rp::from_base_url("https://Mail.Example.test/").unwrap();
        assert_eq!(
            (r.id.as_str(), r.origin.as_str()),
            ("mail.example.test", "https://mail.example.test")
        );
        let r = Rp::from_base_url("http://localhost:8080").unwrap();
        assert_eq!(
            (r.id.as_str(), r.origin.as_str()),
            ("localhost", "http://localhost:8080")
        );
        let r = Rp::from_base_url("https://m.test:443").unwrap();
        assert_eq!(r.origin, "https://m.test");
        assert_eq!(Rp::from_base_url("ftp://x").map(|r| r.id), None);
        assert!(register_allowed("https://mail.example.test"));
        assert!(register_allowed("http://127.0.0.1:8080"));
        assert!(!register_allowed("http://mail.example.test"));
    }

    #[test]
    fn es256_register_and_login() {
        let mut s = Soft::ec();
        let cred = register(&s);
        assert_eq!(cred.alg, ALG_ES256);
        assert_eq!(cred.cred_id, b64url_encode(&[7; 16]));
        assert_eq!(cred.sign_count, 0);
        // A counter-less authenticator (always 0) is fine.
        assert_eq!(check(&cred, 0, &login_ok(&s)), Ok(0));
        s.count = 5;
        assert_eq!(check(&cred, 0, &login_ok(&s)), Ok(5));
    }

    #[test]
    fn rs256_register_and_login() {
        let mut s = Soft::rsa();
        let cred = register(&s);
        assert_eq!(cred.alg, ALG_RS256);
        s.count = 1;
        assert_eq!(check(&cred, 0, &login_ok(&s)), Ok(1));
    }

    #[test]
    fn small_rsa_refused() {
        let key = cbor(&Value::Map(vec![
            (int(1), int(3)),
            (int(3), int(-257)),
            (int(-1), Value::Bytes(vec![0xff; 128])),
            (int(-2), Value::Bytes(vec![1, 0, 1])),
        ]));
        assert_eq!(parse_cose(&key), Err(Error::Key));
        for n in [vec![], vec![0u8; 300]] {
            let key = cbor(&Value::Map(vec![
                (int(1), int(3)),
                (int(3), int(-257)),
                (int(-1), Value::Bytes(n)),
                (int(-2), Value::Bytes(vec![1, 0, 1])),
            ]));
            assert_eq!(parse_cose(&key), Err(Error::Key), "empty / all-zero n");
        }
        let other_alg = cbor(&Value::Map(vec![(int(1), int(1)), (int(3), int(-8))]));
        assert_eq!(parse_cose(&other_alg), Err(Error::Key));
    }

    #[test]
    fn registration_failures() {
        let s = Soft::ec();
        let good_ad = s.auth_data(&rp().id, FLAG_UP | FLAG_UV, true);
        let cd = |t: &str, c: &str, o: &str| client_data(t, c, o);
        let origin = rp().origin;
        let cases: Vec<(Vec<u8>, Vec<u8>, Error)> = vec![
            (
                cd("webauthn.create", CHAL, "https://evil.test"),
                good_ad.clone(),
                Error::Origin,
            ),
            (
                cd("webauthn.get", CHAL, &origin),
                good_ad.clone(),
                Error::Type,
            ),
            (
                cd("webauthn.create", "b3RoZXI", &origin),
                good_ad.clone(),
                Error::Challenge,
            ),
            (
                cd("webauthn.create", CHAL, &origin),
                s.auth_data("evil.test", FLAG_UP | FLAG_UV, true),
                Error::RpIdHash,
            ),
            (
                cd("webauthn.create", CHAL, &origin),
                s.auth_data(&rp().id, FLAG_UP, true),
                Error::UserVerification,
            ),
            (
                cd("webauthn.create", CHAL, &origin),
                s.auth_data(&rp().id, FLAG_UP | FLAG_UV, false),
                Error::NoCredential,
            ),
        ];
        for (c, ad, want) in cases {
            assert_eq!(
                verify_registration(&rp(), CHAL, &c, &attestation(ad)).unwrap_err(),
                want
            );
        }
        let cross = format!(
            r#"{{"type":"webauthn.create","challenge":"{CHAL}","origin":"{origin}","crossOrigin":true}}"#
        );
        assert_eq!(
            verify_registration(&rp(), CHAL, cross.as_bytes(), &attestation(good_ad)).unwrap_err(),
            Error::CrossOrigin
        );
        assert_eq!(
            verify_registration(&rp(), CHAL, b"{}", b"x").unwrap_err(),
            Error::ClientData
        );
    }

    #[test]
    fn assertion_failures() {
        let mut s = Soft::ec();
        let cred = register(&s);
        s.count = 3;
        let origin = rp().origin;

        let wrong_origin = assert_with(
            &s,
            client_data("webauthn.get", CHAL, "https://mail.example.test.evil"),
            &rp().id,
            FLAG_UP | FLAG_UV,
        );
        assert_eq!(check(&cred, 0, &wrong_origin), Err(Error::Origin));

        let wrong_rp = assert_with(
            &s,
            client_data("webauthn.get", CHAL, &origin),
            "example.test",
            FLAG_UP | FLAG_UV,
        );
        assert_eq!(check(&cred, 0, &wrong_rp), Err(Error::RpIdHash));

        // A replayed response carries the old challenge, which no longer matches.
        let replay = assert_with(
            &s,
            client_data("webauthn.get", "b2xkLWNoYWxsZW5nZQ", &origin),
            &rp().id,
            FLAG_UP | FLAG_UV,
        );
        assert_eq!(check(&cred, 0, &replay), Err(Error::Challenge));

        let no_uv = assert_with(
            &s,
            client_data("webauthn.get", CHAL, &origin),
            &rp().id,
            FLAG_UP,
        );
        assert_eq!(check(&cred, 0, &no_uv), Err(Error::UserVerification));

        let create_type = assert_with(
            &s,
            client_data("webauthn.create", CHAL, &origin),
            &rp().id,
            FLAG_UP | FLAG_UV,
        );
        assert_eq!(check(&cred, 0, &create_type), Err(Error::Type));

        let mut bad = login_ok(&s);
        let last = bad.sig.len() - 1;
        bad.sig[last] ^= 1;
        assert_eq!(check(&cred, 0, &bad), Err(Error::Signature));

        // Signed by another key.
        let other = register(&Soft::ec());
        assert_eq!(check(&other, 0, &login_ok(&s)), Err(Error::Signature));

        // Tampered authData (signature no longer covers it).
        let mut t = login_ok(&s);
        t.ad[36] ^= 0x10;
        assert_eq!(check(&cred, 0, &t), Err(Error::Signature));

        // Counter: equal or lower than stored = cloned authenticator.
        assert_eq!(check(&cred, 3, &login_ok(&s)), Err(Error::SignCount));
        assert_eq!(check(&cred, 9, &login_ok(&s)), Err(Error::SignCount));
        s.count = 0;
        assert_eq!(check(&cred, 9, &login_ok(&s)), Err(Error::SignCount));

        // Wrong user handle.
        s.count = 4;
        let sg = login_ok(&s);
        let r = verify_assertion(
            &rp(),
            CHAL,
            HANDLE,
            Stored {
                public_key: &cred.public_key,
                sign_count: 0,
            },
            Assertion {
                client_data_json: &sg.cd,
                authenticator_data: &sg.ad,
                signature: &sg.sig,
                user_handle: Some(b"someone else"),
            },
        );
        assert_eq!(r, Err(Error::UserHandle));
    }

    #[test]
    fn client_challenge_reads_the_claim() {
        let cd = client_data("webauthn.get", CHAL, BASE);
        assert_eq!(client_challenge(&cd).unwrap(), CHAL);
        assert_eq!(client_challenge(b"nope"), Err(Error::ClientData));
    }
}
