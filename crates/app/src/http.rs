use axum::Router;
use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::db::Db;
use crate::health;

#[derive(OpenApi)]
#[openapi(info(title = "rainbowshoes API"))]
struct ApiDoc;

fn routes_with_docs() -> OpenApiRouter<Db> {
    OpenApiRouter::with_openapi(ApiDoc::openapi())
        .routes(routes!(health::healthz))
        .routes(routes!(health::readyz))
}

pub fn router(db: Db) -> Router {
    let (router, _) = routes_with_docs().with_state(db).split_for_parts();
    router
}

/// The OpenAPI document the web client is generated from.
pub fn openapi() -> utoipa::openapi::OpenApi {
    routes_with_docs().split_for_parts().1
}
