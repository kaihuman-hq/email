//! maud templates. Bootstrap ships only the bare shell.

use maud::{DOCTYPE, Markup, html};

pub fn shell() -> Markup {
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { "Mail" }
            }
            body {
                main #app { p { "Mail server is running." } }
            }
        }
    }
}
