use axum::{Router, middleware};
use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::admin::{self, AdminAppState, AdminBasicAuth};
use crate::admin_api;
use crate::db::Db;
use crate::health;

#[derive(OpenApi)]
#[openapi(info(title = "rainbowshoes API"))]
struct ApiDoc;

fn health_routes() -> OpenApiRouter<Db> {
    OpenApiRouter::with_openapi(ApiDoc::openapi())
        .routes(routes!(health::healthz))
        .routes(routes!(health::readyz))
}

fn admin_route_table() -> OpenApiRouter<AdminAppState> {
    OpenApiRouter::new()
        .routes(routes!(admin_api::list_products))
        .routes(routes!(admin_api::get_product_detail))
        .routes(routes!(admin_api::search_characters))
        .routes(routes!(admin_api::approve_candidate))
        .routes(routes!(admin_api::reject_candidate))
        .routes(routes!(admin_api::add_manual_character))
        .routes(routes!(admin_api::delete_manual_character))
        .routes(routes!(admin_api::complete_product_review))
        .routes(routes!(admin_api::get_evaluation_summary))
        .routes(routes!(admin::get_evaluation_records))
        .routes(routes!(admin_api::set_evaluation_bucket))
        .routes(routes!(admin_api::delete_evaluation_bucket))
}

fn admin_routes(auth: AdminBasicAuth) -> OpenApiRouter<AdminAppState> {
    admin_route_table()
        .fallback(admin_api::admin_not_found)
        .layer(middleware::from_fn(admin_api::require_json_content_type))
        .layer(middleware::from_fn_with_state(
            auth,
            admin::require_admin_basic_auth,
        ))
}

pub fn router(db: Db, admin_auth: AdminBasicAuth) -> Router {
    let admin_state = AdminAppState {
        db: db.clone(),
        auth: admin_auth.clone(),
    };
    let (health_router, _) = health_routes().with_state(db).split_for_parts();
    let (admin_router, _) = admin_routes(admin_auth)
        .with_state(admin_state)
        .split_for_parts();
    health_router.nest("/api/v1/admin", admin_router)
}

/// The OpenAPI document the web client is generated from.
pub fn openapi() -> utoipa::openapi::OpenApi {
    let (_, mut doc) = health_routes().split_for_parts();
    let (_, admin_doc) = OpenApiRouter::new()
        .nest("/api/v1/admin", admin_route_table())
        .split_for_parts();
    doc.merge(admin_doc);
    doc
}
