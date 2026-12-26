//! The owners of the nodes of a program (ADR-0148, step M1).

use std::borrow::Cow;
use std::fmt;

use crate::ast::{ConstantDecl, NodeIds, PackDecl, PerformDecl, Program, TopLevelDecl, VerbDecl};

/// The place of an owner in its program: the position of its declaration and,
/// for a method of a `perform`, the position of the method inside it.
///
/// REQ-CG-0048: a fact about a node is recorded under its owner and its
/// identity. A method of a `perform`, a generated verb and an instance of a
/// generic verb have no declared identity, and every owner has a place, so the
/// place names the owner. It names it for as long as the declarations of the
/// program, and the methods of its `perform`s, keep their places; the passes
/// that rewrite a body keep them. It means nothing in another program.
///
/// Owners are ordered the way [`Program::owners`] yields them: by declaration,
/// and the methods of one `perform` in the order they are written.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct OwnerId {
    declaration: usize,
    method: Option<usize>,
}

/// The place in words, for a report about a program that has no owner there
/// and so no name for it. Declarations and methods are counted from 0, in the
/// order they are written.
impl fmt::Display for OwnerId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.method {
            None => write!(formatter, "declaration {}", self.declaration),
            Some(method) => {
                write!(formatter, "method {method} of declaration {}", self.declaration)
            }
        }
    }
}

/// A declaration that owns nodes (REQ-CG-0048), as [`Program::owners`] finds
/// it.
#[derive(Clone, Debug)]
pub struct Owner<'a> {
    /// The place of the owner in the program it was found in.
    pub id: OwnerId,
    /// The name a report gives the owner: the name of the verb, the constant
    /// or the pack, and `Role for Type::name` for a method.
    pub name: Cow<'a, str>,
    /// The identities the owner gave to its nodes.
    pub node_ids: &'a NodeIds,
    /// The declaration the nodes are written in.
    pub body: OwnerBody<'a>,
}

/// The declaration that the nodes of an owner are written in.
#[derive(Clone, Copy, Debug)]
pub enum OwnerBody<'a> {
    /// A verb: the nodes of its body.
    Verb(&'a VerbDecl),
    /// A method of a `perform`: the nodes of its body.
    Method { perform: &'a PerformDecl, method: &'a VerbDecl },
    /// A constant: the nodes of its initializer.
    Constant(&'a ConstantDecl),
    /// A pack: the nodes of the default values of its fields.
    Pack(&'a PackDecl),
}

impl Program {
    /// REQ-CG-0048: the owners of the nodes of the program, each one once:
    /// every verb, every method of a `perform`, every constant and every pack,
    /// in the order they are declared. Every other declaration owns no node.
    pub fn owners(&self) -> impl Iterator<Item = Owner<'_>> {
        let declarations = self.declarations.iter().enumerate();
        declarations.flat_map(|(place, declaration)| declaration_owners(place, declaration))
    }

    /// REQ-CG-0048: visits every verb and every method of a `perform`, each with the identity
    /// that [`Program::owners`] gives it, to change its body where it stands.
    pub(crate) fn for_each_verb_mut(&mut self, mut visit: impl FnMut(OwnerId, &mut VerbDecl)) {
        for (place, declaration) in self.declarations.iter_mut().enumerate() {
            match declaration {
                TopLevelDecl::Verb(verb) => {
                    visit(OwnerId { declaration: place, method: None }, verb);
                }
                TopLevelDecl::Perform(perform) => {
                    for (position, method) in perform.methods.iter_mut().enumerate() {
                        visit(OwnerId { declaration: place, method: Some(position) }, method);
                    }
                }
                _ => {}
            }
        }
    }
}

/// REQ-CG-0048: the owners that the declaration at `place` holds: the
/// declaration itself, the methods of a `perform`, or none.
fn declaration_owners(place: usize, declaration: &TopLevelDecl) -> impl Iterator<Item = Owner<'_>> {
    let id = OwnerId { declaration: place, method: None };
    let (whole, perform) = match declaration {
        TopLevelDecl::Verb(verb) => {
            let name = Cow::Borrowed(verb.name.as_str());
            let body = OwnerBody::Verb(verb);
            (Some(Owner { id, name, node_ids: &verb.node_ids, body }), None)
        }
        TopLevelDecl::Constant(constant) => {
            let name = Cow::Borrowed(constant.name.as_str());
            let body = OwnerBody::Constant(constant);
            (Some(Owner { id, name, node_ids: &constant.node_ids, body }), None)
        }
        TopLevelDecl::Pack(pack) => {
            let name = Cow::Borrowed(pack.name.as_str());
            let body = OwnerBody::Pack(pack);
            (Some(Owner { id, name, node_ids: &pack.node_ids, body }), None)
        }
        TopLevelDecl::Perform(perform) => (None, Some(perform)),
        TopLevelDecl::ExternalVerb(_)
        | TopLevelDecl::Struct(_)
        | TopLevelDecl::Serialize(_)
        | TopLevelDecl::Enum(_)
        | TopLevelDecl::Role(_)
        | TopLevelDecl::OpenSibling(_)
        | TopLevelDecl::Import(_) => (None, None),
    };
    let methods = perform.into_iter().flat_map(move |perform| method_owners(place, perform));
    whole.into_iter().chain(methods)
}

/// REQ-CG-0048: the methods of the `perform` declared at `place`, in the order
/// they are written.
fn method_owners(place: usize, perform: &PerformDecl) -> impl Iterator<Item = Owner<'_>> {
    perform.methods.iter().enumerate().map(move |(position, method)| Owner {
        id: OwnerId { declaration: place, method: Some(position) },
        name: Cow::Owned(format!(
            "{} for {}::{}",
            perform.role_name,
            perform.target.spelling(),
            method.name
        )),
        node_ids: &method.node_ids,
        body: OwnerBody::Method { perform, method },
    })
}
