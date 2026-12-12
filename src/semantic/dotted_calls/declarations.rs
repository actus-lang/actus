//! The declarations of a program that the fix of a dotted call reads: the
//! verbs and methods a name could mean.

use std::collections::BTreeMap;

use crate::ast::{Param, Program, Role, TopLevelDecl};

/// A verb or method that a dotted call could name, by its name alone: the
/// parameter the receiver would be, its declared role, and the names of the
/// parameters after it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Candidate {
    pub(super) label: &'static str,
    pub(super) role: Role,
    pub(super) parameters: Vec<String>,
}

impl Candidate {
    /// The candidate a callable is, when its first parameter is `self`.
    fn of(parameters: &[Param]) -> Option<Self> {
        let (receiver, rest) = parameters.split_first()?;
        (receiver.name == "self").then(|| Self {
            label: "self",
            role: receiver.role.clone(),
            parameters: rest.iter().map(|parameter| parameter.name.clone()).collect(),
        })
    }

    fn intrinsic(label: &'static str, role: Role, parameters: &[&str]) -> Self {
        Self { label, role, parameters: parameters.iter().map(|name| (*name).to_owned()).collect() }
    }
}

/// The candidates of every name: each top-level verb whose first parameter is
/// `self`, each role method, and each perform method that no role declares
/// (a performed role method is the candidate its role declares).
#[derive(Default)]
pub(super) struct Declarations {
    candidates: BTreeMap<String, Vec<Candidate>>,
}

impl Declarations {
    pub(super) fn of(program: &Program) -> Self {
        let mut declarations = Self::default();
        let mut role_methods = BTreeMap::<&str, Vec<&str>>::new();
        for declaration in &program.declarations {
            match declaration {
                TopLevelDecl::Verb(verb) => declarations.add(&verb.name, &verb.params),
                TopLevelDecl::ExternalVerb(verb) => declarations.add(&verb.name, &verb.params),
                TopLevelDecl::Role(role) => {
                    for method in &role.methods {
                        declarations.add(&method.name, &method.params);
                        role_methods.entry(&role.name).or_default().push(&method.name);
                    }
                }
                _ => {}
            }
        }
        for declaration in &program.declarations {
            let TopLevelDecl::Perform(perform) = declaration else { continue };
            let declared = role_methods.get(perform.role_name.as_str());
            for method in &perform.methods {
                if !declared.is_some_and(|names| names.contains(&method.name.as_str())) {
                    declarations.add(&method.name, &method.params);
                }
            }
        }
        declarations
    }

    fn add(&mut self, name: &str, parameters: &[Param]) {
        if let Some(candidate) = Candidate::of(parameters) {
            self.candidates.entry(name.to_owned()).or_default().push(candidate);
        }
    }

    /// Every verb or method that `name` could mean, with the two intrinsics.
    pub(super) fn candidates_of(&self, name: &str) -> Vec<Candidate> {
        let mut candidates = self.candidates.get(name).cloned().unwrap_or_default();
        match name {
            "place" => candidates.push(Candidate::intrinsic("arena", Role::Ins, &["value"])),
            "raw_slice" => {
                candidates.push(Candidate::intrinsic("buffer", Role::Abs, &["start", "length"]));
            }
            _ => {}
        }
        candidates
    }
}
