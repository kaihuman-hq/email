//! Markup shared by the auth pages (`/login`, `/security`, `/auth/enrol`; pages in A7/A8).

use maud::{Markup, html};

/// The passkey button script (`web/src/auth.ts`, own vite entry). External module only:
/// CSP `script-src 'self'` forbids inline code.
pub fn auth_script() -> Markup {
    html! { script type="module" src=(super::asset_url("assets/auth.js")) {} }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_tag_is_external_module() {
        let s = auth_script().into_string();
        assert!(
            s.starts_with(r#"<script type="module" src="/assets/auth.js"#),
            "{s}"
        );
        assert!(s.ends_with("></script>"), "{s}");
    }
}
