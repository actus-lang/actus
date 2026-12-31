//! The guard of a `case` arm: what it may give, and what it may not change (ADR-0016).

mod access;
mod watch;

pub(crate) use watch::GuardWatch;
