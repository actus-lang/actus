//! Discovery of the MSVC and Windows SDK library directories that a hosted
//! Windows link needs when `LIB` is not set (ADR-0138).
//!
//! `discovery` is the pure core: it takes the environment values and the
//! answers of `vswhere.exe` and the registry through a probe, and looks only at
//! the directory trees those answers name. `environment` is the thin part that
//! reads the real process environment and runs `vswhere.exe` and `reg.exe`.

mod discovery;
mod environment;

pub(crate) use environment::library_search_paths;

#[cfg(test)]
mod tests;
