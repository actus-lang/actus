mod arena;
mod declarations;
mod dispatch;
mod explicit_arguments;
mod raw_slice;
mod receiver_calls;
mod receiver_decisions;

pub(in crate::semantic) use arena::written_label;
pub(in crate::semantic) use receiver_calls::{NamedByReceiver, ReceiverMethod, named_receiver};
pub(crate) use receiver_decisions::ReceiverDecisions;
