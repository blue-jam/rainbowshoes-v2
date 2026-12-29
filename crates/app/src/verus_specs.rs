//! Specs of outside types and functions. Only the verifier compiles this file.

use axum::extract::State;
use axum::http::StatusCode;
use vstd::prelude::*;

verus! {

// TRUSTED: opaque stand-in for the http crate's type; nothing is assumed about its contents.
#[verifier::external_type_specification]
#[verifier::external_body]
pub struct ExStatusCode(StatusCode);

// TRUSTED: axum's extractor is a plain tuple struct; this only names it.
#[verifier::external_type_specification]
#[verifier::reject_recursive_types(S)]
pub struct ExState<S>(State<S>);

/// The value of `StatusCode::OK`.
pub uninterp spec fn status_ok() -> StatusCode;

/// The value of `StatusCode::SERVICE_UNAVAILABLE`.
pub uninterp spec fn status_unavailable() -> StatusCode;

/// 応答が 200 OK である。
pub open spec fn is_200_ok(status: StatusCode) -> bool {
    status == status_ok()
}

/// 応答が 503 Service Unavailable である。
pub open spec fn is_503_service_unavailable(status: StatusCode) -> bool {
    status == status_unavailable()
}

// TRUSTED: names the http crate's constant; nothing is assumed about its number.
pub assume_specification[ StatusCode::OK ] -> (status: StatusCode)
    ensures
        is_200_ok(status),
;

// TRUSTED: names the http crate's constant; nothing is assumed about its number.
pub assume_specification[ StatusCode::SERVICE_UNAVAILABLE ] -> (status: StatusCode)
    ensures
        is_503_service_unavailable(status),
;

// TRUSTED: opaque stand-in for the listing to read; the choice only passes it on.
#[verifier::external_type_specification]
#[verifier::external_body]
pub struct ExTarget(crate::shops::Target);

} // verus!
