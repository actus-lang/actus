//! The type of an `Ok` or an `Err` that names none (ADR-0136): the `Result` of the place that
//! receives it. The analysis finds it while it judges the constructor, and writes it into the
//! program, so whoever reads the judged program finds the type at every constructor.

use std::collections::BTreeMap;

use crate::ast::{Expr, LanguageEnum, NodeId, NodeIds, OwnerId, Program, Rewriting, TypeName};
use crate::semantic::analyzer::Analyzer;
use crate::semantic::errors::{SemanticError, SemanticErrorKind};
use crate::semantic::normalization::is_conditional_value;

/// The types of the constructors of each owner that name none, by the node of the constructor.
/// REQ-TYPE-0094
pub(in crate::semantic) type ConstructedTypes = BTreeMap<OwnerId, BTreeMap<NodeId, TypeName>>;

impl Analyzer {
    /// Judges the constructor `constructor`: at the type that it names, or at the type of its
    /// place.
    /// REQ-TYPE-0015, REQ-TYPE-0094
    pub(in crate::semantic) fn visit_constructor(
        &mut self,
        constructor: &Expr,
    ) -> Result<(), SemanticError> {
        let Expr::Constructor { enum_type, variant, arguments, parentheses, span, id } =
            constructor
        else {
            unreachable!("the constructor visitor received an expression that is no constructor")
        };
        let built = match enum_type {
            Some(written) => written.clone(),
            None => self.type_at_place(constructor)?,
        };
        let written = parentheses.then_some(arguments.as_slice());
        self.validate_enum_constructor(&built, variant, written, (*span, *id))
    }

    /// The `Result` that the place of `constructor`, which names no type, expects, and keeps it for
    /// the constructor. The declaration of the expected type answers and not its name. A place that
    /// expects no `Result` gives the constructor no type (E1067): it names one of the two
    /// participants of a `Result`, and nothing says what the other one is.
    /// REQ-TYPE-0094
    fn type_at_place(&mut self, constructor: &Expr) -> Result<TypeName, SemanticError> {
        let Expr::Constructor { variant, arguments, span, id, .. } = constructor else {
            unreachable!()
        };
        let expected = self.expected_expression_type.as_ref();
        let result = expected.filter(|ty| ty.language_enum() == Some(LanguageEnum::Result));
        let Some(result) = result else {
            let kind =
                SemanticErrorKind::UnresolvedResultConstructor { constructor: variant.clone() };
            return Err(SemanticError { kind, span: *span });
        };
        // The constructor makes the value, whatever the place that receives it does with it.
        let built = TypeName { reference_role: None, ..result.clone() };
        let observes = built.arguments.iter().any(|slot| slot.reference_role.is_some());
        let chooses = |value: &Expr| is_conditional_value(value.ungrouped());
        if observes && arguments.iter().any(|argument| chooses(&argument.expression)) {
            self.nodes.observing_constructors.insert(*id, built.clone());
        }
        self.nodes.constructed_types.insert(*id, built.clone());
        Ok(built)
    }

    /// The enum type of the value that `constructor` makes: the one that it names, or the one that
    /// its place gave it when it was judged. `None` for a constructor without a type that is not
    /// judged yet, and for another expression.
    /// REQ-TYPE-0094
    pub(in crate::semantic) fn constructed_type<'a>(
        &'a self,
        constructor: &'a Expr,
    ) -> Option<&'a TypeName> {
        let Expr::Constructor { enum_type, id, .. } = constructor else { return None };
        enum_type.as_ref().or_else(|| self.nodes.constructed_types.get(id))
    }
}

impl Analyzer {
    /// [`Analyzer::constructed_type`] of a constructor that the analysis has judged.
    ///
    /// # Panics
    ///
    /// When the constructor names no type and none was found: the rule asks before the analysis
    /// has judged the node, which is a fault of the compiler and never of the program.
    pub(in crate::semantic) fn judged_type_of<'a>(&'a self, constructor: &'a Expr) -> &'a TypeName {
        self.constructed_type(constructor).unwrap_or_else(|| {
            panic!("internal compiler error: the type of the constructor {constructor:?} is asked")
        })
    }
}

/// Writes at every constructor of `program` that names no type the one that `types` has for it.
/// REQ-TYPE-0094
pub(in crate::semantic) fn write_constructed_types(
    program: &mut Program,
    types: &ConstructedTypes,
) {
    program.for_each_verb_mut(|owner, verb| {
        if let Some(types) = types.get(&owner) {
            verb.rewrite_body(&mut WrittenTypes { types });
        }
    });
}

/// The types of the constructors of the owner that is rewritten.
struct WrittenTypes<'a> {
    types: &'a BTreeMap<NodeId, TypeName>,
}

impl Rewriting for WrittenTypes<'_> {
    fn expression(&mut self, expression: &mut Expr, _ids: &mut NodeIds) {
        if let Expr::Constructor { enum_type: enum_type @ None, id, .. } = expression {
            *enum_type = self.types.get(id).cloned();
        }
    }
}
