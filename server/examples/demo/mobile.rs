//! `DEMO_MOBILE_DIST=<dir>` serves the Expo web export at `/m/` (mock demo only), with
//! `index.html` as the fallback for client-side routes.

use axum::Router;
use tower_http::services::{ServeDir, ServeFile};

/// The router with `/m/` added when `DEMO_MOBILE_DIST` names a directory.
pub fn attach(router: Router) -> Router {
    let Some(dir) = std::env::var_os("DEMO_MOBILE_DIST").map(std::path::PathBuf::from) else {
        return router;
    };
    println!("serving {} at /m/", dir.display());
    let files = ServeDir::new(&dir).fallback(ServeFile::new(dir.join("index.html")));
    router.nest_service("/m", files)
}
