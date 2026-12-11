use std::collections::{BTreeMap, HashMap, HashSet};

use crate::ast::{BuiltinType, Capability, Effect, EnumDef, ReturnAccess, RoleDecl, StructDef};
use crate::lexer::SourceSpan;
use crate::semantic::OwnershipCause;

use super::super::conditional_origins::ConditionalOrigin;
use super::super::model::SemanticModel;
use super::super::origins::Origin;
use super::super::ownership::{EndedArenas, LoopArenas};
use super::super::program_facts::ForeignViewCheck;
use super::super::view_values::ArmValue;

pub(crate) struct ScopeFrame {
    pub(crate) span: crate::lexer::SourceSpan,
    pub(crate) bindings: HashMap<String, usize>,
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
    pub(crate) active_borrow_ids: HashSet<usize>,
    /// The binding index of the owner each borrow froze.
    pub(crate) borrow_owner_indices: HashMap<usize, usize>,
    pub(crate) signatures: HashMap<String, super::super::calls::VerbSignature>,
    pub(crate) signature_origins: HashMap<String, (bool, SourceSpan)>,
    pub(crate) local_signatures: HashSet<String>,
    pub(crate) imported_signatures: HashSet<String>,
    pub(crate) constants: HashMap<String, crate::ast::TypeName>,
    pub(crate) constant_initializers: HashMap<String, crate::ast::Expr>,
    pub(crate) loop_boundaries: Vec<usize>,
    /// Ownership of every binding when each enclosing loop was entered, so a
    /// move that survives to the next iteration can be found (ADR-0016).
    pub(crate) loop_entry_ownership: Vec<Vec<crate::semantic::state::OwnershipState>>,
    /// For each enclosing loop, the ownership of the bindings declared before
    /// it at every `break` that targets it. The state after the loop is the
    /// join of these (ADR-0016).
    pub(crate) loop_break_ownership: Vec<Vec<Vec<crate::semantic::state::OwnershipState>>>,
    /// For each enclosing loop, the names that its body uses (BUG-0246).
    pub(crate) loop_names: Vec<super::loop_moves::LoopNames>,
    /// For each enclosing loop, the views that places outside it keep.
    pub(crate) loop_views: Vec<super::loop_views::LoopViews>,
    /// The span of the latest move, drop or revival of each binding, for the
    /// diagnostic that reports a change carried into the next loop iteration.
    pub(crate) ownership_change_spans: HashMap<usize, SourceSpan>,
    pub(crate) current_return_type: Option<BuiltinType>,
    pub(crate) current_return_type_name: Option<crate::ast::TypeName>,
    pub(crate) current_return_access: Option<ReturnAccess>,
    /// The `abs` parameters that a view returned by the verb may observe.
    pub(crate) view_sources: Vec<usize>,
    /// What is rejected when a call gives a foreign view, by the body it stands in
    /// (REQ-VIEW-0116).
    pub(crate) foreign_view_checks:
        std::cell::RefCell<Vec<(crate::semantic::VerbBody, ForeignViewCheck)>>,
    /// What each `abs` binding observes (REQ-VIEW-0102).
    pub(crate) binding_origins: HashMap<usize, Origin>,
    /// What the views observe that the value of a binding holds, on the path that is analysed,
    /// so a returned or stored value can be checked against its sources (ADR-0046 2.3).
    pub(crate) binding_held_views: HashMap<usize, Origin>,
    /// What the value of each analysed `if` and `case` observes and holds (ADR-0046 2.3).
    pub(crate) conditional_origins: HashMap<ExpressionCacheKey, ConditionalOrigin>,
    /// The type of the value of each analysed branch of an `if` that names a binding of the
    /// branch, which nothing names once the branch ends.
    pub(crate) branch_tails: HashMap<ExpressionCacheKey, BranchTail>,
    /// What is known of the value of each analysed arm of an `if` or a `case`.
    pub(crate) arm_values: HashMap<ExpressionCacheKey, ArmValue>,
    /// The signature that each analysed call of the program took: of a verb, a role method, a C
    /// function or the instance of a generic verb.
    pub(crate) call_signatures: HashMap<ExpressionCacheKey, super::super::calls::VerbSignature>,
    /// The borrows that freeze the source of a view at the scope of the
    /// binding that holds it, which is not always the scope that stored it
    /// (ADR-0046 2.3). A branch join gives them back after it.
    pub(crate) holder_borrow_ids: HashSet<usize>,
    /// The borrows that a view held by a temporary takes on its source: a
    /// struct literal, an enum constructor or a call result that holds a view.
    /// They end after a call that consumes the temporary or at the end of a
    /// statement that discards it (REQ-VIEW-0099); otherwise, like any view,
    /// at the end of the block, which covers every binding that receives it.
    pub(crate) temporary_view_borrows: HashSet<usize>,
    pub(crate) struct_types: HashMap<String, StructDef>,
    pub(crate) pack_types: HashMap<String, crate::ast::PackDecl>,
    pub(crate) enum_types: HashMap<String, EnumDef>,
    pub(crate) role_types: HashMap<String, RoleDecl>,
    pub(crate) performances: HashSet<(String, String)>,
    /// Where each performance of a role for a type was written: the module of the program that
    /// holds a copy of it (`None` for a declaration of the program itself) and its span
    /// (REQ-TYPE-0028).
    pub(crate) performance_places: HashMap<(String, String), (Option<String>, SourceSpan)>,
    /// The methods that a type performs, by the type and the name: for each role the signature
    /// of the one that performs it.
    pub(crate) performance_methods:
        HashMap<(String, String), BTreeMap<String, super::super::calls::VerbSignature>>,
    /// What the calls of the program mean, when an analysis decided it before.
    pub(crate) receiver_decisions: super::super::methods::ReceiverDecisions,
    pub(crate) reachable_performances: HashSet<super::super::model::ReachablePerformance>,
    pub(crate) drop_types: HashSet<String>,
    pub(crate) binding_struct_types: HashMap<usize, crate::ast::TypeName>,
    pub(crate) binding_struct_type_names: HashMap<usize, crate::ast::TypeName>,
    pub(crate) binding_struct_type_applications: HashMap<usize, crate::ast::TypeName>,
    pub(crate) binding_type_names: HashMap<usize, crate::ast::TypeName>,
    pub(crate) binding_enum_types: HashMap<usize, crate::ast::TypeName>,
    pub(crate) binding_enum_type_applications: HashMap<usize, crate::ast::TypeName>,
    pub(crate) binding_dynamic_roles: HashMap<usize, String>,
    pub(crate) binding_arena_provenance: HashMap<usize, usize>,
    pub(crate) binding_scope_depth: HashMap<usize, usize>,
    pub(crate) arena_scope_depth: HashMap<usize, usize>,
    /// The arenas that ended while their owner lives on, because it was given another one, on
    /// the path that is analysed (REQ-CLEAN-0068).
    pub(crate) ended_arenas: EndedArenas,
    /// For each enclosing loop, the arenas that ended before it and on the paths out of it.
    pub(crate) loop_arenas: Vec<LoopArenas>,
    /// `erg` and `dat` arena parameters assigned an arena that the verb created.
    pub(crate) reassigned_arena_parameters: HashSet<usize>,
    pub(crate) field_arena_provenance: HashMap<(usize, String), usize>,
    pub(crate) expression_arena_provenance: HashMap<ExpressionCacheKey, usize>,
    pub(crate) next_arena_id: usize,
    /// For each literal and constructor being analysed, the parts that it takes from generated
    /// locals once all of its parts were evaluated (REQ-CLEAN-0091).
    pub(crate) taken_parts: Vec<Vec<(crate::ast::Expr, SourceSpan, OwnershipCause)>>,
    /// Bindings that are parameters of the verb being analyzed.
    pub(crate) parameter_bindings: HashSet<usize>,
    pub(crate) generic_scopes: Vec<HashSet<String>>,
    pub(crate) const_generic_scopes: Vec<HashSet<String>>,
    pub(crate) generic_bounds: HashMap<String, Vec<String>>,
    pub(crate) generic_instances: super::super::generics::GenericInstanceCache,
    /// The types that the program writes or makes, each with the generic verb
    /// or type around it (REQ-TYPE-0038).
    pub(crate) held_types: Vec<(Option<String>, crate::ast::TypeName)>,
    /// The entries of `held_types`.
    pub(crate) known_held_types: HashSet<(Option<String>, crate::ast::TypeName)>,
    pub(crate) current_generic_owner: Option<String>,
    pub(crate) current_generic_owner_verb: Option<crate::ast::DeclarationId>,
    pub(crate) current_expression_scope: usize,
    pub(crate) next_expression_scope: usize,
    pub(crate) expected_expression_type: Option<crate::ast::TypeName>,
    pub(crate) inferred_expression_types: HashMap<ExpressionCacheKey, crate::ast::TypeName>,
    pub(crate) case_result_types: HashMap<ExpressionCacheKey, crate::ast::TypeName>,
    /// The integer type that an `if` value took from its declared target, so
    /// that its literal arms are typed by it (ADR-0119).
    pub(crate) if_result_types: HashMap<ExpressionCacheKey, crate::ast::TypeName>,
    pub(crate) type_registry: super::super::types::TypeRegistry,
    pub(crate) discarded_expression: bool,
    /// The byte ranges of the expressions that are the value of an arm of a `case` or an `if` whose value
    /// is used: such a tail is received by the construct, not discarded (REQ-TYPE-0019).
    pub(crate) value_tail_spans: std::collections::HashSet<(usize, usize)>,
    /// The span of the `case` or `if` whose value a `return` returns. Each of
    /// its arms leaves the verb by a `return` of its own, so each arm gets an
    /// exit list of its own (ADR-0125); the `case` or `if` takes it.
    pub(crate) returned_arms: Option<crate::lexer::SourceSpan>,
    /// The span of the expression of the `return` being analysed, so that a
    /// `return case` in a verb that returns nothing is known as one.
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
    /// The canonical target type of the `perform` whose method is being
    /// analysed; `None` while a plain verb is analysed. The direct-recursion
    /// checks read it to tell the method from a verb of the same name
    /// (REQ-EFF-0004).
    pub(crate) current_performance_target: Option<String>,
    /// The signature of the role method that each call `name(self: ROLE x,
    /// ...)` of the verb being analysed resolved to, by the span and the name of the call, so the bounded
    /// budget costs the call by the contract of that method and not by its
    /// name (REQ-EFF-0004, BUG-0204).
    pub(crate) receiver_call_signatures:
        HashMap<(usize, usize, String), super::super::calls::VerbSignature>,
    /// Every binding that a name resolved to since the verb began (REQ-TYPE-0023). A binding is
    /// used when its name is mentioned anywhere in its scope, whatever the role or the path.
    pub(crate) used_bindings: std::cell::RefCell<HashSet<usize>>,
    /// The `erg` bindings of the verb being analysed that hold a `Result` or an `Option`, which
    /// are reported at the end of the verb when nothing used them (REQ-TYPE-0023).
    pub(crate) unhandled_candidates: Vec<super::statements::UnhandledCandidate>,
}

impl Analyzer {
    pub(crate) fn expression_cache_key(&self, span: SourceSpan) -> ExpressionCacheKey {
        (self.current_expression_scope, span.start, span.end)
    }
}
