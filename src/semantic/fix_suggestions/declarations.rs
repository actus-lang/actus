use crate::ast::{
    Block, EnumDef, IfBranch, Program, Role, Stmt, StructDef, TopLevelDecl, VerbDecl,
};
use crate::lexer::SourceSpan;

/// The one verb called `callee`. Programs that repeat a declaration are not
/// ambiguous; two different verbs of that name are, and give `None`.
pub(super) fn find_verb<'a>(programs: &[&'a Program], callee: &str) -> Option<&'a VerbDecl> {
    let simple = callee.rsplit("::").next().unwrap_or(callee);
    let mut found: Option<&VerbDecl> = None;
    for program in programs {
        for declaration in &program.declarations {
            let TopLevelDecl::Verb(verb) = declaration else { continue };
            if verb.name != callee && verb.name != simple {
                continue;
            }
            match found {
                Some(first) if first.params != verb.params => return None,
                Some(_) => {}
                None => found = Some(verb),
            }
        }
    }
    found
}

/// Whether a role of `programs`, or a `perform`, has a method called `name`.
pub(super) fn declares_method(programs: &[&Program], name: &str) -> bool {
    let mut declarations = programs.iter().flat_map(|program| &program.declarations);
    declarations.any(|declaration| match declaration {
        TopLevelDecl::Role(role) => role.methods.iter().any(|method| method.name == name),
        TopLevelDecl::Perform(perform) => perform.methods.iter().any(|method| method.name == name),
        _ => false,
    })
}

/// The one struct called `name`, written the way the analyzer names a type.
pub(super) fn find_struct<'a>(programs: &[&'a Program], name: &str) -> Option<&'a StructDef> {
    let simple = type_base_name(name);
    let mut matches =
        programs.iter().flat_map(|program| &program.declarations).filter_map(|declaration| {
            match declaration {
                TopLevelDecl::Struct(definition) if definition.name == simple => Some(definition),
                _ => None,
            }
        });
    let first = matches.next()?;
    matches.all(|other| other.fields == first.fields).then_some(first)
}

/// The one enum called `name`.
pub(super) fn find_enum<'a>(programs: &[&'a Program], name: &str) -> Option<&'a EnumDef> {
    let simple = type_base_name(name);
    let mut matches =
        programs.iter().flat_map(|program| &program.declarations).filter_map(|declaration| {
            match declaration {
                TopLevelDecl::Enum(definition) if definition.name == simple => Some(definition),
                _ => None,
            }
        });
    let first = matches.next()?;
    matches.all(|other| other.variants == first.variants).then_some(first)
}

/// `Name` for `abs Name[Int]` or `module::Name`.
fn type_base_name(name: &str) -> &str {
    let name = ["abs ", "ins ", "erg ", "dat "]
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))
        .unwrap_or(name);
    let name = name.split('[').next().unwrap_or(name);
    name.rsplit("::").next().unwrap_or(name)
}

/// The role of the binding `name` at the offset `at`: the last declaration
/// before `at` in the verb that holds `at`, or its parameter. Scopes are not
/// told apart, which is why callers use it only to rule a fix out.
pub(super) fn binding_role(programs: &[&Program], at: SourceSpan, name: &str) -> Option<Role> {
    let verb =
        programs.iter().flat_map(|program| &program.declarations).find_map(|declaration| {
            match declaration {
                TopLevelDecl::Verb(verb)
                    if verb.span.start <= at.start && at.end <= verb.span.end =>
                {
                    Some(verb)
                }
                _ => None,
            }
        })?;
    let mut role =
        verb.params.iter().find(|param| param.name == name).map(|param| param.role.clone());
    declared_before(&verb.body, at.start, name, &mut role);
    role
}

fn declared_before(block: &Block, before: usize, name: &str, role: &mut Option<Role>) {
    for statement in &block.statements {
        match statement {
            Stmt::OwnerDecl { role: declared, name: declared_name, span, .. }
                if declared_name == name && span.start < before =>
            {
                *role = Some(declared.clone());
            }
            Stmt::If { then_branch, else_branch, .. } => {
                declared_before(then_branch, before, name, role);
                if let Some(IfBranch::Block(block)) = else_branch {
                    declared_before(block, before, name, role);
                }
            }
            Stmt::Loop(body) | Stmt::Block(body) => declared_before(body, before, name, role),
            Stmt::ForRange { binding, body, .. } | Stmt::ForArray { binding, body, .. } => {
                if binding.name == name && binding.span.start < before {
                    *role = Some(binding.role.clone());
                }
                declared_before(body, before, name, role);
            }
            _ => {}
        }
    }
}
