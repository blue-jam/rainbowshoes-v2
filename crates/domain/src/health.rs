use vstd::prelude::*;

verus! {

/// Whether the service may receive requests.
#[derive(Clone, Copy)]
pub enum Readiness {
    Ready,
    NotReady,
}

/// HEALTH-1: データベースが応答するときは必ず「準備完了」、応答しないときは必ず「準備未完了」。
pub open spec fn ready_exactly_when_the_database_is_up(database_up: bool, state: Readiness) -> bool {
    state is Ready <==> database_up
}

pub fn readiness(database_up: bool) -> (state: Readiness)
    ensures
        ready_exactly_when_the_database_is_up(database_up, state),
{
    if database_up {
        Readiness::Ready
    } else {
        Readiness::NotReady
    }
}

} // verus!

#[cfg(test)]
mod spots {
    use super::*;
    use vstd::pervasive::runtime_assert;
    #[allow(unused_imports)] // `verus!` needs the prelude only under the verifier
    use vstd::prelude::*;

    verus! {

    /// pdd_spot: a reachable database means ready.
    #[test]
    fn spot_database_up_is_ready() {
        let r = readiness(true);
        runtime_assert(matches!(r, Readiness::Ready));
    }

    /// pdd_spot: an unreachable database means not ready.
    #[test]
    fn spot_database_down_is_not_ready() {
        let r = readiness(false);
        runtime_assert(matches!(r, Readiness::NotReady));
    }

    /// pdd_refute: the contract never reports ready while the database is down.
    #[cfg(pdd_refute = "ready_without_database")]
    #[test]
    fn refute_ready_without_database() {
        let r = readiness(false);
        runtime_assert(matches!(r, Readiness::Ready));
    }

    } // verus!
}
