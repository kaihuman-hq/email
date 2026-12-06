//! Login factors (round 3, WS-A): password hashing (`password`) and the WebAuthn passkey
//! verifier (`passkey`). Pure logic plus the argon2 worker gate; routes live in
//! `web/auth_routes.rs`.

pub mod passkey;
pub mod password;
