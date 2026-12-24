mod arm_types;
mod if_arms;
mod known_types;
mod normalize;
mod spans;

pub(crate) use normalize::normalize_program;

#[cfg(test)]
mod tests;
