//! Login factors (round 3, WS-A): password hashing (`password`), the WebAuthn passkey
//! verifier (`passkey`) and its stateless challenges (`challenge`). Pure logic plus the
//! argon2 worker gate; routes live in `web/auth_routes.rs`.

pub mod challenge;
pub mod passkey;
pub mod password;
