use crate::lexer::SourceSpan;

use super::callable::{ExternalVerbDecl, MetaAttribute, Param, VerbDecl};
use super::data::{EnumDef, PackDecl, SerializeDecl, StructDef};
use super::types::{ReturnType, TypeName};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Program {
    pub file_metadata: Vec<crate::ast::LimitlessScope>,
    pub declarations: Vec<TopLevelDecl>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TopLevelDecl {
    Constant(ConstantDecl),
    Verb(VerbDecl),
    ExternalVerb(ExternalVerbDecl),
    Struct(StructDef),
    Pack(PackDecl),
    Serialize(SerializeDecl),
    Enum(EnumDef),
    Role(RoleDecl),
    Perform(PerformDecl),
    OpenSibling(OpenSiblingDecl),
    Import(ImportDecl),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConstantDecl {
    pub is_open: bool,
    pub doc: Option<String>,
    pub name: String,
    pub ty: TypeName,
    pub initializer: crate::ast::Expr,
    /// REQ-CG-0048: the identities given to the nodes of the initializer.
    pub node_ids: crate::ast::NodeIds,
    pub span: SourceSpan,
    /// The declaration that this is, or that this is a copy of; set by plan annotation.
    pub identity: Option<crate::ast::DeclarationId>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OpenSiblingDecl {
    pub doc: Option<String>,
    pub name: String,
    /// `open unit x;` opens `x` for its unit only (ADR-0111).
    pub unit: bool,
    pub span: SourceSpan,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportDecl {
    pub path: String,
    pub alias: Option<String>,
    pub is_open: bool,
    pub selected: Vec<String>,
    pub grouped: bool,
    pub span: SourceSpan,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RoleDecl {
    pub is_open: bool,
    pub doc: Option<String>,
    pub name: String,
    pub methods: Vec<RoleMethod>,
    /// The identity of this declaration, set by plan annotation (REQ-TYPE-0025).
    pub identity: Option<super::DeclarationId>,
    pub span: SourceSpan,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RoleMethod {
    pub doc: Option<String>,
    pub metadata: Vec<MetaAttribute>,
    pub name: String,
    pub params: Vec<Param>,
    pub return_type: Option<ReturnType>,
    pub span: SourceSpan,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PerformDecl {
    pub is_open: bool,
    pub module_import: bool,
    pub module_import_namespace: Option<String>,
    /// The module whose declaration this is when the program holds a copy of it: the role and the
    /// target type are named the way that module names them (REQ-TYPE-0025).
    pub provider_module: Option<String>,
    pub doc: Option<String>,
    pub role_name: String,
    /// The declared role `role_name` names, resolved by plan annotation. A
    /// builtin role such as `Drop` has none (REQ-TYPE-0025).
    pub role_type: Option<TypeName>,
    pub target: TypeName,
    pub methods: Vec<VerbDecl>,
    pub span: SourceSpan,
}

impl PerformDecl {
    /// Whether it is the drop contract of its target (REQ-CLEAN-0007): the role is the `Drop` of
    /// the language, and not a role that a module declares with this name.
    pub fn is_drop_contract(&self) -> bool {
        self.role_type.is_none() && self.role_name == "Drop"
    }

    /// The name of the role in a native symbol: the identity name of a role that
    /// two modules declare, else the role name as written.
    ///
    /// REQ-CG-0020
    pub fn role_symbol_name(&self) -> String {
        self.role_type
            .as_ref()
            .and_then(TypeName::shared_symbol_name)
            .unwrap_or_else(|| self.role_name.clone())
    }
}
