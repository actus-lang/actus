//! The methods that the roles and the performances of a program declare. A method is reached through
//! its role, so it is no name of its module: an editor feature that starts from a name looks here
//! beside the declarations of the module.

use crate::ast::{Param, PerformDecl, ReturnType, RoleDecl, RoleId, TopLevelDecl};
use crate::lexer::SourceSpan;
use crate::semantic::{CallableId, MethodId};

use super::declaration_index::NamedDeclaration;
use super::hover::{contract_documentation, type_name, verb_form};

/// One method, as a role declares it or as a type performs it.
pub(super) struct RoleMethodForm<'a> {
    /// What a call that reaches the method names; `None` in a program that is only parsed.
    pub(super) named: Option<NamedDeclaration>,
    /// The declaration that holds the method, `role Counter` or `perform Counter for Meter`.
    pub(super) holder: String,
    pub(super) name: &'a str,
    pub(super) params: &'a [Param],
    pub(super) return_type: Option<&'a ReturnType>,
    pub(super) documentation: Option<String>,
    pub(super) span: SourceSpan,
}

impl RoleMethodForm<'_> {
    /// The method under the declaration that holds it, which says who performs the action.
    pub(super) fn signature(&self) -> String {
        format!("{}\nverb {}{}", self.holder, self.name, verb_form(self.params, self.return_type))
    }
}

/// The methods that `declaration` holds. What another module performs is declared there.
pub(super) fn methods_of(declaration: &TopLevelDecl) -> Vec<RoleMethodForm<'_>> {
    match declaration {
        TopLevelDecl::Role(role) => declared_methods(role),
        TopLevelDecl::Perform(perform) if !perform.module_import => performed_methods(perform),
        _ => Vec::new(),
    }
}

fn declared_methods(role: &RoleDecl) -> Vec<RoleMethodForm<'_>> {
    let methods = role.methods.iter().map(|method| {
        let named = role.identity.map(|identity| {
            let role = RoleId::Declared(identity);
            NamedDeclaration::RoleMethod(MethodId { role, name: method.name.clone() })
        });
        RoleMethodForm {
            named,
            holder: format!("role {}", role.name),
            name: &method.name,
            params: &method.params,
            return_type: method.return_type.as_ref(),
            documentation: method.doc.clone(),
            span: method.span,
        }
    });
    methods.collect()
}

fn performed_methods(perform: &PerformDecl) -> Vec<RoleMethodForm<'_>> {
    let holder = format!("perform {} for {}", perform.role_name, type_name(&perform.target));
    let methods = perform.methods.iter().map(|method| RoleMethodForm {
        named: CallableId::of_method(perform, &method.name).and_then(NamedDeclaration::of_callable),
        holder: holder.clone(),
        name: &method.name,
        params: &method.params,
        return_type: method.return_type.as_ref(),
        documentation: contract_documentation(method.doc.as_deref(), method.contract.as_ref()),
        span: method.span,
    });
    methods.collect()
}
