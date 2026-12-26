use crate::ast::{EnumDef, Expr, TypeName};
use crate::lexer::SourceSpan;

use crate::semantic::analyzer::Analyzer;
use crate::semantic::errors::SemanticError;

impl Analyzer {
    /// The enum that `type_name` names; `None` for a type parameter with the name of one, which
    /// has no variants.
    /// REQ-TYPE-0081
    pub(in crate::semantic) fn named_enum(&self, type_name: &TypeName) -> Option<&EnumDef> {
        self.enum_types.get(&type_name.name).filter(|_| !type_name.is_type_parameter())
    }

    pub(in crate::semantic) fn expression_enum_type(&self, expression: &Expr) -> Option<String> {
        if let Some(type_name) = self.resolved_type_name(expression)
            && self.enum_types.contains_key(&type_name.name)
        {
            return Some(type_name.name.clone());
        }
        match expression {
            Expr::Call { callee, .. } => self.signatures.get(callee).and_then(|signature| {
                let return_type = signature.return_type_name.as_ref()?;
                self.enum_types.contains_key(&return_type.name).then(|| return_type.name.clone())
            }),
            Expr::Constructor { enum_type, .. } => Some(enum_type.name.clone()),
            Expr::Grouping { expression, .. } | Expr::Borrow { expression, .. } => {
                self.expression_enum_type(expression)
            }
            Expr::Identifier { name, span, .. } => {
                self.binding(name, *span).ok().and_then(|index| {
                    self.binding_enum_types.get(&index).map(|type_name| type_name.name.clone())
                })
            }
            Expr::Case { branches, .. } => branches.iter().find_map(|branch| match &branch.body {
                crate::ast::CaseBody::Expression(expression) => {
                    self.expression_enum_type(expression)
                }
                crate::ast::CaseBody::Block(_) => None,
            }),
            _ => None,
        }
    }

    pub(in crate::semantic) fn expression_enum_type_application(
        &self,
        expression: &Expr,
    ) -> Option<String> {
        self.enum_type_application(expression).map(|type_name| canonical_type_name(&type_name))
    }

    pub(in crate::semantic) fn record_enum_binding(
        &mut self,
        name: &str,
        type_name: &TypeName,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let enum_name = &type_name.name;
        if !self.enum_types.contains_key(enum_name) {
            return Ok(());
        }
        let index = self.binding(name, span)?;
        self.binding_enum_types.insert(index, type_name.clone());
        if !type_name.arguments.is_empty() {
            self.binding_enum_type_applications.insert(index, type_name.clone());
        }
        Ok(())
    }

    /// Keeps the enum that the binding `name` holds, when its initializer, which was judged, hands
    /// one over.
    /// REQ-CG-0079
    pub(in crate::semantic) fn record_initializer_enum_type(
        &mut self,
        name: &str,
        initializer: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let held = self.type_of(initializer);
        let held = held.map(|held| self.spelled(held, initializer.span()));
        let Some(type_name) = held.filter(|held| self.named_enum(held).is_some()) else {
            return Ok(());
        };
        let index = self.binding(name, span)?;
        self.binding_enum_types.insert(index, type_name.clone());
        if !type_name.arguments.is_empty() {
            self.binding_enum_type_applications.insert(index, type_name);
        }
        Ok(())
    }

    pub(in crate::semantic) fn enum_type_application(
        &self,
        expression: &Expr,
    ) -> Option<crate::ast::TypeName> {
        if let Expr::Constructor { enum_type: type_name, .. } = expression
            && self.enum_types.contains_key(&type_name.name)
        {
            return Some(type_name.clone());
        }
        if let Some(type_name) = self.resolved_type_name(expression)
            && self.enum_types.contains_key(&type_name.name)
        {
            return Some(type_name.clone());
        }
        match expression {
            Expr::Call { callee, .. } => self.signatures.get(callee).and_then(|signature| {
                let return_type = signature.return_type_name.as_ref()?;
                self.enum_types.contains_key(&return_type.name).then(|| return_type.clone())
            }),
            Expr::Case { branches, .. } => branches.iter().find_map(|branch| match &branch.body {
                crate::ast::CaseBody::Expression(expression) => {
                    self.enum_type_application(expression)
                }
                crate::ast::CaseBody::Block(_) => None,
            }),
            Expr::Try { expression, .. } => self.enum_type_application(expression),
            _ => None,
        }
    }
}

fn canonical_type_name(type_name: &crate::ast::TypeName) -> String {
    let role = type_name
        .reference_role
        .as_ref()
        .map(|role| match role {
            crate::ast::Role::Abs => "abs ",
            crate::ast::Role::Ins => "ins ",
            crate::ast::Role::Erg => "erg ",
            crate::ast::Role::Dat => "dat ",
        })
        .unwrap_or("");
    if type_name.arguments.is_empty() {
        return format!("{role}{}", type_name.name);
    }
    format!(
        "{role}{}[{}]",
        type_name.name,
        type_name.arguments.iter().map(canonical_type_name).collect::<Vec<_>>().join(",")
    )
}
