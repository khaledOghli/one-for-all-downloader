//! The web interface, compiled into the binary.

use axum::http::{StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "../../ui/dist"]
#[allow_missing = true]
struct Ui;

pub async fn serve(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let asset = Ui::get(path).map(|f| (path, f));
    // Views live in the URL; anything that is not a file is the app itself.
    let found = asset.or_else(|| (!path.contains('.')).then(|| Ui::get("index.html")).flatten().map(|f| ("index.html", f)));
    match found {
        Some((name, f)) => {
            let cache = if name.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
            ([(header::CONTENT_TYPE, f.metadata.mimetype().to_string()), (header::CACHE_CONTROL, cache.to_string())], f.data).into_response()
        }
        None if path.is_empty() => (StatusCode::NOT_FOUND, "The interface is not built yet. Run `npm run build` in ui/.").into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}
