use crate::lexer::SourceSpan;
use crate::semantic::errors::BranchConstruct;
use crate::semantic::state::{AccessState, OwnershipState};

/// What an event does to the state of a binding.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OwnershipEventKind {
    /// The value, or a field path of it, moved to another owner. The state
    /// after is `Moved` or `PartiallyMoved`.
    Moved,
    /// The value the binding held was released: by an explicit `drop` (the
    /// state after is `Dropped`) or by an assignment that replaces it (the
    /// state after is `Active`, because the new value is stored in the same
    /// step).
    Dropped,
    /// A moved, partially moved or dropped owner owns a value again, by an
    /// assignment to the owner or to the field path that moved out.
    Reinitialized,
    /// A view of the binding begins: its access state is frozen.
    Frozen,
    /// A view of the binding ends: its access state is mutable again.
    Released,
    /// An `ins` loan of the binding begins: its access state is suspended.
    Loaned,
    /// An `ins` loan of the binding ends: its access state is mutable again.
    Returned,
    /// The analysis goes back to the state before a construct, at the start
    /// of a branch of an `if`, an arm of a `case`, or after a `case` guard.
    Restored,
    /// The states of the paths of an `if`, a `case` or a loop are joined after
    /// the construct.
    Joined,
}

/// The construct that caused an event, as data. Names that identify a place
/// in the program (a callee, a parameter, a field) are carried as written;
/// numbers are the ids of the model (`BorrowRecord::id`,
/// `ExclusiveLoan::id`) or binding indices.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OwnershipCause {
    /// A `dat` argument of `callee` for `parameter`.
    DatArgument { callee: String, parameter: String },
    /// An `erg` argument of `callee` for `parameter`: a new owner inside the
    /// callee.
    ErgArgument { callee: String, parameter: String },
    /// The value is the initializer of an owner binding.
    Binding,
    /// The value is assigned to a binding.
    Assignment,
    /// The value is stored in an array element.
    ElementAssignment,
    /// The value is assigned to the field `field` of an owner.
    FieldAssignment { field: String },
    /// The subject of a `case dat`.
    CaseSubject,
    /// The operand of a `?`, whose payload the action takes.
    Try,
    /// A `return` of the binding.
    Return,
    /// The binding is the value of a block, an `if` branch or a `case` arm.
    BlockValue,
    /// The initializer of the field `field` of a struct literal of
    /// `struct_name`.
    FieldInitializer { struct_name: String, field: String },
    /// The payload of an enum or `Result` constructor.
    Payload,
    /// An explicit `drop`.
    ExplicitDrop,
    /// An assignment replaced the value the owner held.
    Replacement,
    /// The view with the borrow id `borrow_id` froze the binding. `holder` is
    /// the binding that holds the view when the view was stored in a binding
    /// that already exists.
    View { borrow_id: usize, holder: Option<usize> },
    /// The view with the borrow id `borrow_id` ended.
    ViewEnded { borrow_id: usize },
    /// A branch join gave back the freeze of the view `borrow_id`, which
    /// belongs to the binding that holds it, not to the branch.
    ViewRefrozen { borrow_id: usize },
    /// The `ins` loan `loan_id` of an argument of `callee` for `parameter`.
    Loan { callee: String, parameter: String, loan_id: usize },
    /// The `ins` loan `loan_id` ended with its call.
    LoanEnded { loan_id: usize },
    /// The loans of fields of the binding ended with their scope.
    FieldLoansEnded,
    /// A branch or arm of the construct begins from the state before it.
    BranchStart(BranchConstruct),
    /// The paths of the construct are joined after it.
    BranchJoin(BranchConstruct),
    /// A `case` guard was analysed; what it did to the state is undone.
    Guard,
}

/// One change of the ownership or access state of a binding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OwnershipEvent {
    pub kind: OwnershipEventKind,
    /// The construct that causes the event. A restore starts at the start of
    /// its branch; a release or a join lies at the end of its scope or
    /// construct, as an empty span.
    pub span: SourceSpan,
    pub ownership_after: OwnershipState,
    pub access_after: AccessState,
    pub cause: OwnershipCause,
}

/// The events of every binding of a model, by binding index.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct OwnershipHistory {
    per_binding: Vec<Vec<OwnershipEvent>>,
}

impl OwnershipHistory {
    /// The events of `binding`, in the order the analyzer recorded them.
    pub fn events(&self, binding: usize) -> &[OwnershipEvent] {
        self.per_binding.get(binding).map_or(&[], Vec::as_slice)
    }

    /// The number of events of all bindings.
    pub fn event_count(&self) -> usize {
        self.per_binding.iter().map(Vec::len).sum()
    }

    pub(super) fn push(&mut self, binding: usize, event: OwnershipEvent) {
        if self.per_binding.len() <= binding {
            self.per_binding.resize_with(binding + 1, Vec::new);
        }
        self.per_binding[binding].push(event);
    }
}
