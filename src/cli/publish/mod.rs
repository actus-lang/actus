//! `actus publish`: the command, the publication to a static registry and the
//! publication through the registry service.

mod command;
mod remote;
mod service;

pub(super) use command::publish_command;
pub(super) use service::signed_in_token;
