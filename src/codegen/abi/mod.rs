mod aggregate;
mod enum_layout;
mod variant_tags;

pub use aggregate::{
    BackendAggregateFragment, BackendAggregateLocation, BackendDirectAggregateAbi,
    LARGE_AGGREGATE_THRESHOLD,
};
pub use enum_layout::BackendEnumLayout;
pub(crate) use enum_layout::validate_failure;
pub(crate) use variant_tags::{OPTION_NONE, OPTION_SOME, RESULT_ERR, RESULT_OK, language_variants};
