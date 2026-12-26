use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{BuiltinType, Capability, Effect, EnumDef, ReturnAccess, RoleDecl, StructDef};
use crate::lexer::SourceSpan;
use crate::semantic::OwnershipCause;

use super::super::model::SemanticModel;
use super::super::ownership::{ArenaParts, EndedArenas, LoopArenas, PlacedValue};
use super::super::program_facts::ForeignViewCheck;
use super::super::views::ArmValue;
use super::super::views::ConditionalOrigin;
use super::super::views::Origin;

pub(crate) struct ScopeFrame {
    pub(crate) span: crate::lexer::SourceSpan,
    pub(crate) bindings: BTreeMap<String, usize>,
    pub(crate) borrow_ids: Vec<usize>,
    pub(crate) declaration_indices: Vec<usize>,
    pub(crate) payload_cleanup: Vec<(usize, String, String, String)>,
    /// The `abs` bindings of this scope that hold a fresh owner nothing else owns: their whole
    /// value is that owner on every path. REQ-CLEAN-0082, REQ-CLEAN-0024
    pub(crate) held_values: Vec<usize>,
}

/// The type of the value of a branch, in the forms in which it is asked.
#[derive(Clone)]
pub(crate) struct BranchTail {
    pub(crate) name: Option<String>,
    pub(crate) resolved: Option<crate::ast::TypeName>,
    pub(crate) builtin: Option<BuiltinType>,
}

pub(crate) type ExpressionCacheKey = (usize, usize, usize);

#[derive(Default)]
pub(crate) struct Analyzer {
    /// Whether the program was accepted before, and this is the analysis of it for its
    /// lowering, with the instances of its generic verbs in their place.
    pub(crate) accepted: bool,
    pub(crate) model: SemanticModel,
    pub(crate) scopes: Vec<ScopeFrame>,
    pub(crate) next_borrow_id: usize,
    pub(crate) next_loan_id: usize,
    /// The binding and field path that each call being analysed lends with
    /// `ins`, while its arguments are analysed (REQ-VIEW-0046).
    pub(crate) pending_call_loans: Vec<(usize, String)>,
    pub(crate) active_borrow_ids: BTreeSet<usize>,
    /// The binding index of the owner each borrow froze.
    pub(crate) borrow_owner_indices: BTreeMap<usize, usize>,
    pub(crate) signatures: BTreeMap<String, super::super::calls::VerbSignature>,
    pub(crate) signature_origins: BTreeMap<String, (bool, SourceSpan)>,
    pub(crate) local_signatures: BTreeSet<String>,
    pub(crate) imported_signatures: BTreeSet<String>,
    pub(crate) constants: BTreeMap<String, crate::ast::TypeName>,
    pub(crate) constant_initializers: BTreeMap<String, crate::ast::Expr>,
    pub(crate) loop_boundaries: Vec<usize>,
    /// Ownership of every binding when each enclosing loop was entered, so a
    /// move that survives to the next iteration can be found (ADR-0016).
    pub(crate) loop_entry_ownership: Vec<Vec<crate::semantic::state::OwnershipState>>,
    /// For each enclosing loop, the ownership of the bindings declared before
    /// it at every `break` that targets it. The state after the loop is the
    /// join of these (ADR-0016).
    pub(crate) loop_break_ownership: Vec<Vec<Vec<crate::semantic::state::OwnershipState>>>,
    /// For each enclosing loop, the names that its body uses (BUG-0246).
    pub(crate) loop_names: Vec<super::loops::LoopNames>,
    /// For each enclosing loop, the views that places outside it keep.
    pub(crate) loop_views: Vec<super::loops::LoopViews>,
    /// The span of the latest move, drop or revival of each binding, for the
    /// diagnostic that reports a change carried into the next loop iteration.
    pub(crate) ownership_change_spans: BTreeMap<usize, SourceSpan>,
    /// The owners that no path holds because a conditional handed them over on one path and
    /// released them on another, on the path that is analysed, with that conditional
    /// (REQ-OWN-0116). An owner leaves the map when it is given a value again.
    pub(crate) ended_apart: BTreeMap<usize, crate::semantic::Conditional>,
    /// The releases that the short form of the conditionals analysed so far means: the arms
    /// that get a `drop` statement (REQ-OWN-0111).
    pub(crate) arm_releases: Vec<crate::semantic::implied_releases::ArmRelease>,
    pub(crate) current_return_type_name: Option<crate::ast::TypeName>,
    pub(crate) current_return_access: Option<ReturnAccess>,
    /// The `abs` parameters that a view returned by the verb may observe.
    pub(crate) view_sources: Vec<usize>,
    /// What is rejected when a call gives a foreign view, by the body it stands in
    /// (REQ-VIEW-0116).
    pub(crate) foreign_view_checks:
        std::cell::RefCell<Vec<(crate::semantic::VerbBody, ForeignViewCheck)>>,
    /// What each `abs` binding observes (REQ-VIEW-0102).
    pub(crate) binding_origins: BTreeMap<usize, Origin>,
    /// What the views observe that the value of a binding holds, on the path that is analysed,
    /// so a returned or stored value can be checked against its sources (ADR-0046 2.3).
    pub(crate) binding_held_views: BTreeMap<usize, Origin>,
    /// What the value of each analysed `if` and `case` observes and holds (ADR-0046 2.3).
    pub(crate) conditional_origins: BTreeMap<ExpressionCacheKey, ConditionalOrigin>,
    /// The type of the value of each analysed branch of an `if` that names a binding of the
    /// branch, which nothing names once the branch ends.
    pub(crate) branch_tails: BTreeMap<ExpressionCacheKey, BranchTail>,
    /// What is known of the value of each analysed arm of an `if` or a `case`.
    pub(crate) arm_values: BTreeMap<ExpressionCacheKey, ArmValue>,
    /// The signature that each analysed call of the program took: of a verb, a role method, a C
    /// function or the instance of a generic verb.
    pub(crate) call_signatures: BTreeMap<ExpressionCacheKey, super::super::calls::VerbSignature>,
    /// The borrows that freeze the source of a view at the scope of the
    /// binding that holds it, which is not always the scope that stored it
    /// (ADR-0046 2.3). A branch join gives them back after it.
    pub(crate) holder_borrow_ids: BTreeSet<usize>,
    /// The borrows that a view held by a temporary takes on its source: a
    /// struct literal, an enum constructor or a call result that holds a view.
    /// They end after a call that consumes the temporary or at the end of a
    /// statement that discards it (REQ-VIEW-0099); otherwise, like any view,
    /// at the end of the block, which covers every binding that receives it.
    pub(crate) temporary_view_borrows: BTreeSet<usize>,
    pub(crate) struct_types: BTreeMap<String, StructDef>,
    pub(crate) pack_types: BTreeMap<String, crate::ast::PackDecl>,
    pub(crate) enum_types: BTreeMap<String, EnumDef>,
    /// How the unit spells each type that it and its modules declare (REQ-CG-0078).
    pub(crate) declared_types: super::super::types::DeclaredTypes,
    pub(crate) role_types: BTreeMap<String, RoleDecl>,
    pub(crate) performances: BTreeSet<(String, String)>,
    /// Where each performance of a role for a type was written: the module of the program that
    /// holds a copy of it (`None` for a declaration of the program itself) and its span
    /// (REQ-TYPE-0028).
    pub(crate) performance_places: BTreeMap<(String, String), (Option<String>, SourceSpan)>,
    /// The methods that a type performs, by the type and the name: for each role the signature
    /// of the one that performs it.
    pub(crate) performance_methods:
        BTreeMap<(String, String), BTreeMap<String, super::super::calls::VerbSignature>>,
    /// What the calls of the program mean, when an analysis decided it before.
    pub(crate) receiver_decisions: super::super::methods::ReceiverDecisions,
    pub(crate) reachable_performances: BTreeSet<super::super::model::ReachablePerformance>,
    pub(crate) drop_types: BTreeSet<String>,
    pub(crate) binding_struct_types: BTreeMap<usize, crate::ast::TypeName>,
    pub(crate) binding_struct_type_names: BTreeMap<usize, crate::ast::TypeName>,
    pub(crate) binding_struct_type_applications: BTreeMap<usize, crate::ast::TypeName>,
    pub(crate) binding_type_names: BTreeMap<usize, crate::ast::TypeName>,
    pub(crate) binding_enum_types: BTreeMap<usize, crate::ast::TypeName>,
    pub(crate) binding_enum_type_applications: BTreeMap<usize, crate::ast::TypeName>,
    pub(crate) binding_dynamic_roles: BTreeMap<usize, String>,
    pub(crate) binding_arena_provenance: BTreeMap<usize, usize>,
    pub(crate) binding_scope_depth: BTreeMap<usize, usize>,
    pub(crate) arena_scope_depth: BTreeMap<usize, usize>,
    /// The arenas that ended while their owner lives on, because it was given another one, on
    /// the path that is analysed (REQ-CLEAN-0068).
    pub(crate) ended_arenas: EndedArenas,
    /// What the arenas depend on that owners had before paths with different ones met.
    pub(crate) arena_parts: BTreeMap<usize, ArenaParts>,
    /// The arenas of the values that the path that is analysed keeps from the start of the turn of
    /// the innermost loop.
    pub(crate) turn_places: BTreeMap<PlacedValue, usize>,
    /// For each enclosing loop, the arenas that ended before it and on the paths out of it.
    pub(crate) loop_arenas: Vec<LoopArenas>,
    /// `erg` and `dat` arena parameters assigned an arena that the verb created.
    pub(crate) reassigned_arena_parameters: BTreeSet<usize>,
    pub(crate) field_arena_provenance: BTreeMap<(usize, String), usize>,
    pub(crate) expression_arena_provenance: BTreeMap<ExpressionCacheKey, usize>,
    pub(crate) next_arena_id: usize,
    /// For each literal and constructor being analysed, the parts that it takes from generated
    /// locals once all of its parts were evaluated (REQ-CLEAN-0091).
    pub(crate) taken_parts: Vec<Vec<(crate::ast::Expr, SourceSpan, OwnershipCause)>>,
    /// Bindings that are parameters of the verb being analyzed.
    pub(crate) parameter_bindings: BTreeSet<usize>,
    pub(crate) generic_scopes: Vec<BTreeSet<String>>,
    pub(crate) const_generic_scopes: Vec<BTreeSet<String>>,
    pub(crate) generic_bounds: BTreeMap<String, Vec<String>>,
    pub(crate) generic_instances: super::super::generics::GenericInstanceCache,
    /// The types that the program writes or makes, each with the generic verb
    /// or type around it (REQ-TYPE-0038).
    pub(crate) held_types: Vec<(Option<String>, crate::ast::TypeName)>,
    /// The entries of `held_types`.
    pub(crate) known_held_types: BTreeSet<(Option<String>, crate::ast::TypeName)>,
    /// The type parameters whose participant a generic verb hands to a new owner, each with the
    /// verb (REQ-OWN-0129).
    pub(crate) handed_parameters: BTreeSet<(String, String)>,
    pub(crate) current_generic_owner: Option<String>,
    pub(crate) current_generic_owner_verb: Option<crate::ast::DeclarationId>,
    /// REQ-CG-0057: whether the verb that is judged is an instance of a generic verb that gives
    /// `Void` to a type parameter. It keeps what its verb writes for a participant of that
    /// type parameter, which holds nothing in the instance.
    pub(crate) instance_gives_void: bool,
    /// REQ-CG-0054, REQ-CG-0057: the nodes at which the verb of that instance, as it is written,
    /// hands over a value of a type parameter that the instance gives `Void`.
    pub(crate) void_participants: BTreeSet<crate::ast::NodeId>,
    /// REQ-CG-0054, REQ-CG-0057: what the generic verb that is judged writes, for its
    /// instances; `None` while the analysis judges an owner without type parameters.
    pub(crate) written_verb: Option<crate::semantic::WrittenVerb>,
    /// What the generic verbs of the program write, verb by verb in the order they are judged.
    pub(crate) written_verbs: Vec<crate::semantic::WrittenVerb>,
    pub(crate) current_expression_scope: usize,
    pub(crate) next_expression_scope: usize,
    pub(crate) expected_expression_type: Option<crate::ast::TypeName>,
    pub(crate) inferred_expression_types: BTreeMap<ExpressionCacheKey, crate::ast::TypeName>,
    pub(crate) case_result_types: BTreeMap<ExpressionCacheKey, crate::ast::TypeName>,
    /// The integer type that an `if` value took from its declared target, so
    /// that its literal arms are typed by it (ADR-0119).
    pub(crate) if_result_types: BTreeMap<ExpressionCacheKey, crate::ast::TypeName>,
    pub(crate) type_registry: super::super::types::TypeRegistry,
    /// Whether the expression being visited is the one of an expression statement, or an arm
    /// of the conditional that such a statement or an `if` statement is: nothing takes its
    /// value. An operand is never discarded (`visit_expression`, REQ-TYPE-0019).
    pub(crate) discarded_expression: bool,
    /// The byte ranges of the expressions that are the value of an arm of a `case` or an `if` whose value
    /// is used: such a tail is received by the construct, not discarded (REQ-TYPE-0019).
    pub(crate) value_tail_spans: std::collections::BTreeSet<(usize, usize)>,
    /// The spans of the `if` statements that are the value of the block they end, as the last
    /// statement of an arm of a `case` whose value is used, and of the expressions and the
    /// `if` statements that end their arms. A release of the short form of a conditional is
    /// written before such a value (REQ-OWN-0111).
    pub(crate) valued_if_tails: std::collections::BTreeSet<(usize, usize)>,
    /// The spans of the `if`s that are discarded, and of what ends the arms of such a
    /// conditional: a value that is handed over there has no receiver (REQ-CLEAN-0098).
    pub(crate) unreceived_values: std::collections::BTreeSet<(usize, usize)>,
    /// The byte ranges of the `case`s and `if`s whose value a `return` returns and that are not
    /// analysed yet. Each of their arms leaves the verb by a `return` of its own, so each arm
    /// gets an exit list of its own (ADR-0125). A range is noted for one conditional, and the
    /// conditional takes it: another `return`, in an arm, says nothing about it.
    pub(crate) returned_conditionals: std::collections::BTreeSet<(usize, usize)>,
    /// The span of the expression of the `return` being analysed, while that expression is
    /// analysed.
    pub(crate) returned_expression: Option<crate::lexer::SourceSpan>,
    /// The first `E1160` found inside the expression of the `return` being analysed. It is
    /// reported after the checks of the returned value, so that a returned holder of a temporary
    /// keeps the `E1018` of a view that escapes (REQ-VIEW-0098).
    pub(crate) deferred_fresh_view_field: Option<crate::semantic::SemanticError>,
    pub(crate) expression_value_consumed: bool,
    /// Set by a parent just before it visits the one child whose value is
    /// dropped: a statement expression, the inside of a grouping, or an arm
    /// of a statement `case`. The child's visit takes it, so every other
    /// child sees `false`.
    pub(crate) drops_next_value: bool,
    /// Whether the call being visited has its value dropped.
    pub(crate) call_value_dropped: bool,
    /// Whether the `if` or `case` being visited has its value dropped.
    pub(crate) conditional_value_dropped: bool,
    pub(crate) current_effects: Vec<Effect>,
    pub(crate) current_capabilities: Vec<Capability>,
    pub(crate) current_deterministic: bool,
    pub(crate) current_realtime: bool,
    pub(crate) current_bounded: Option<crate::ast::BoundedContract>,
    pub(crate) current_verb_name: Option<String>,
    /// REQ-CG-0048: the identities that follow those of the verb being analysed. An operand that
    /// the analysis makes to judge a statement, and that is no node of the verb, takes its
    /// identity from here, so it is never the identity of a node of the verb.
    pub(crate) operand_node_ids: crate::ast::NodeIds,
    /// The canonical target type of the `perform` whose method is being
    /// analysed; `None` while a plain verb is analysed. The direct-recursion
    /// checks read it to tell the method from a verb of the same name
    /// (REQ-EFF-0004).
    pub(crate) current_performance_target: Option<String>,
    /// Every binding that a name resolved to since the verb began (REQ-TYPE-0023). A binding is
    /// used when its name is mentioned anywhere in its scope, whatever the role or the path.
    pub(crate) used_bindings: std::cell::RefCell<BTreeSet<usize>>,
    /// What the program wrote in the place of each binding that the analysis made (REQ-DIAG-0030).
    pub(crate) written_names: BTreeMap<usize, String>,
    /// The limits of calls and of depth that a callee of the bounded verb being analysed does not
    /// declare, with the callee (REQ-EFF-0011).
    pub(crate) undeclared_limits: std::cell::RefCell<Vec<(&'static str, String)>>,
    /// The `erg` bindings of the verb being analysed that hold a `Result` or an `Option`, which
    /// are reported at the end of the verb when nothing used them (REQ-TYPE-0023).
    pub(crate) unhandled_candidates: Vec<super::statements::UnhandledCandidate>,
    /// The `case` guard that is being analysed, which only observes the participants held
    /// outside it (REQ-OWN-0011).
    pub(crate) guard_watch: Option<crate::semantic::patterns::GuardWatch>,
    /// What the nodes of the program hand over (REQ-CG-0050): the records that the analysis
    /// makes of each node as it finishes it.
    pub(crate) recording: crate::semantic::expression_types::Recording,
}

impl Analyzer {
    pub(crate) fn expression_cache_key(&self, span: SourceSpan) -> ExpressionCacheKey {
        (self.current_expression_scope, span.start, span.end)
    }
}
