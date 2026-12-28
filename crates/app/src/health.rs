use axum::extract::State;
use axum::http::StatusCode;
use rainbowshoes_domain::health::{Readiness, readiness};
use vstd::prelude::*;

use crate::db::{Db, ping};
#[cfg(verus_only)]
use crate::verus_specs::{is_200_ok, is_503_service_unavailable};

verus! {

/// HEALTH-2: 準備完了なら 200、準備未完了なら 503 を返す。
pub open spec fn answers_200_when_ready_and_503_when_not(state: Readiness, status: StatusCode) -> bool {
    &&& state is Ready ==> is_200_ok(status)
    &&& state is NotReady ==> is_503_service_unavailable(status)
}

/// HEALTH-3: 準備状況の確認は、200 か 503 のどちらかだけを返す。
pub open spec fn answers_only_200_or_503(status: StatusCode) -> bool {
    is_200_ok(status) || is_503_service_unavailable(status)
}

fn status_for(state: Readiness) -> (status: StatusCode)
    ensures
        answers_200_when_ready_and_503_when_not(state, status),
{
    match state {
        Readiness::Ready => StatusCode::OK,
        Readiness::NotReady => StatusCode::SERVICE_UNAVAILABLE,
    }
}

/// Liveness: the process answers HTTP.
// TRUSTED: utoipa generates an OpenAPI description type next to the handler; verified code never uses it.
#[utoipa::path(get, path = "/api/healthz", responses((status = 200, description = "The process is running")))]
pub async fn healthz() -> (status: StatusCode)
    ensures
        is_200_ok(status),
{
    StatusCode::OK
}

/// Readiness: the process can reach what it depends on.
// TRUSTED: utoipa generates an OpenAPI description type next to the handler; verified code never uses it.
#[utoipa::path(
    get,
    path = "/api/readyz",
    responses(
        (status = 200, description = "Ready to serve"),
        (status = 503, description = "A dependency is unreachable"),
    )
)]
pub async fn readyz(db: State<Db>) -> (status: StatusCode)
    ensures
        answers_only_200_or_503(status),
{
    status_for(readiness(ping(&db.0).await))
}

} // verus!
