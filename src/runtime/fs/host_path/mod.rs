//! Host paths of the file bridges: the conversion of an Actus path and the
//! opening of a file by path.

mod bridge;
mod open;

pub(crate) use bridge::{replace_output_path, with_host_path, with_host_paths};
pub use open::{actus_file_open_options_path, actus_file_open_path};
