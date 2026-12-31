//! Specs of outside types and functions. Only the verifier compiles this file.

use axum::body::Body;
use axum::extract::{RawQuery, State};
use axum::http::{Request as HttpRequest, Response as HttpResponse, StatusCode};
use axum::middleware::Next;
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

// TRUSTED: axum's raw query extractor is a plain tuple struct holding `Option<String>`; this only names it.
#[verifier::external_type_specification]
pub struct ExRawQuery(RawQuery);

// TRUSTED: opaque stand-in for axum's Body type; nothing is assumed about its internals.
#[verifier::external_type_specification]
#[verifier::external_body]
pub struct ExBody(Body);

// TRUSTED: opaque stand-in for http::Request<T>; nothing is assumed about its internals.
#[verifier::external_type_specification]
#[verifier::external_body]
#[verifier::reject_recursive_types(T)]
pub struct ExHttpRequest<T>(HttpRequest<T>);

// TRUSTED: opaque stand-in for axum's middleware Next handle; nothing is assumed about its internals.
#[verifier::external_type_specification]
#[verifier::external_body]
pub struct ExNext(Next);

// TRUSTED: opaque stand-in for http::Response<T>; nothing is assumed about its internals.
#[verifier::external_type_specification]
#[verifier::external_body]
#[verifier::reject_recursive_types(T)]
pub struct ExHttpResponse<T>(HttpResponse<T>);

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

} // verus!
