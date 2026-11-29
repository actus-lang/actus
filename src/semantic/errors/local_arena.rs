/// An arena that a verb created leaves the verb (REQ-OWN-0001, E1077): it is
/// returned, alone or inside a value that holds it, or stored into a place the
/// caller owns.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocalArenaEscape {
    /// The arena as written: a binding, or `Arena[N]()` for a fresh one.
    pub arena: String,
    /// The value that holds the arena, when the arena is not the value itself.
    pub holder: Option<String>,
    /// The place the arena is stored into; absent when the verb returns it.
    pub destination: Option<String>,
}
