//! REQ-TYPE-0038: the size of a value, and the types whose values no target
//! holds. The size is the one of a target of 64 bits, where each pointer takes
//! 8 bytes, so every target rejects the same programs.

use std::collections::HashMap;

use crate::ast::{DeclarationIdentity, LanguageEnum, PrimitiveType, TypeName, primitive_type};
use crate::lexer::SourceSpan;
use crate::semantic::TypeSubstitution;
use crate::semantic::analyzer::canonical_type_name;
use crate::semantic::errors::{OversizedValue, SemanticError, SemanticErrorKind};

use super::program::{BodyPlace, Entered, Frame, ProgramFacts, Seen, search, substitution_of};
use super::unit_facts::{Storage, declaration_key, identity_key};

/// The bytes of the largest value: the largest distance between two places of
/// one value that every target and back end can express.
pub(crate) const LARGEST_VALUE: u128 = i32::MAX as u128;

impl ProgramFacts<'_> {
    /// REQ-TYPE-0038: rejects, with `E1170`, a type of the program whose
    /// values take more than [`LARGEST_VALUE`] bytes: where the type is
    /// declared or written, or, for one that a generic verb makes of its type
    /// parameters, at the call that gives them.
    pub(super) fn reject_oversized_values(&self) -> Result<(), SemanticError> {
        let mut sizes = Sizes { program: self, known: HashMap::new() };
        for unit in self.units {
            for (declared, span) in &unit.declared {
                sizes.check(declared, *span, None)?;
            }
            for held in &unit.held {
                sizes.check(held, held.span, None)?;
            }
        }
        let mut entered = Entered::new();
        self.plain_bodies().try_for_each(|place| sizes.check_instances(place, &mut entered))
    }
}

/// The bytes a value takes and the alignment of its place.
#[derive(Clone, Copy)]
struct Size {
    bytes: u128,
    alignment: u128,
}

impl Size {
    /// A type parameter, whose size only a call tells, and a value without
    /// storage.
    const NONE: Self = Self { bytes: 0, alignment: 1 };
    const POINTER: Self = Self::scalar(8);
    const TAG: Self = Self::scalar(4);

    const fn scalar(bytes: u128) -> Self {
        Self { bytes, alignment: if bytes == 0 { 1 } else { bytes } }
    }

    fn then(self, next: Self) -> Self {
        let start = self.bytes.div_ceil(next.alignment).saturating_mul(next.alignment);
        let bytes = start.saturating_add(next.bytes);
        Self { bytes, alignment: self.alignment.max(next.alignment) }
    }

    /// The size of a whole value, which is a multiple of its alignment.
    fn whole(self) -> Self {
        self.then(Self { bytes: 0, alignment: self.alignment })
    }
}

/// The sizes of the types of a program, each computed once.
struct Sizes<'a> {
    program: &'a ProgramFacts<'a>,
    /// The sizes that are known, by identity key.
    known: HashMap<String, Size>,
}

impl Sizes<'_> {
    fn check(
        &mut self,
        type_name: &TypeName,
        span: SourceSpan,
        verb: Option<&str>,
    ) -> Result<(), SemanticError> {
        for argument in &type_name.arguments {
            self.check(argument, span, verb)?;
        }
        let bytes = self.stored(type_name).bytes;
        if bytes <= LARGEST_VALUE {
            return Ok(());
        }
        let type_name = canonical_type_name(type_name);
        let verb = verb.map(str::to_owned);
        let oversized = Box::new(OversizedValue { type_name, bytes, verb });
        let kind = SemanticErrorKind::OversizedValue(oversized);
        Err(SemanticError { kind, span })
    }

    /// Checks the types that the generic verbs make which the body at `place`
    /// calls, directly or through other generic verbs.
    fn check_instances(
        &mut self,
        place: BodyPlace,
        entered: &mut Entered,
    ) -> Result<(), SemanticError> {
        let program = self.program;
        for step in program.calls(&Frame::plain(place)) {
            let (name, span) = (step.name.clone(), step.span);
            let mut look = |frame: &Frame| {
                let body = program.body(frame.place);
                let mut made = body.held.iter().map(|held| frame.read(held));
                match made.find_map(|made| self.check(&made, span, Some(&name)).err()) {
                    Some(error) => Seen::Found(error),
                    None if body.parameters.is_empty() => Seen::Next(Vec::new()),
                    None => Seen::Next(program.calls(frame)),
                }
            };
            if let Some((_, error)) = search(step, entered, &mut look) {
                return Err(error);
            }
        }
        Ok(())
    }

    /// The storage of a value of `type_name`. An arena is a handle of its
    /// storage, which holds its bytes and the word that counts the used ones.
    fn stored(&mut self, type_name: &TypeName) -> Size {
        match (type_name.name.as_str(), type_name.arguments.as_slice()) {
            ("Arena", [capacity]) if type_name.reference_role.is_none() => {
                Size { bytes: count(capacity), alignment: 1 }.then(Size::POINTER)
            }
            _ => self.size(type_name),
        }
    }

    fn size(&mut self, type_name: &TypeName) -> Size {
        if type_name.reference_role.is_some() {
            return Size::POINTER;
        }
        let key = identity_key(type_name);
        if let Some(size) = self.known.get(&key) {
            return *size;
        }
        let size = self.computed(type_name);
        self.known.insert(key, size);
        size
    }

    fn computed(&mut self, type_name: &TypeName) -> Size {
        let program = self.program;
        if let Some(shape) = program.types.get(declaration_key(type_name).as_str()) {
            let substitution = substitution_of(type_name, &shape.parameters);
            return self.storage_size(&shape.storage, &substitution);
        }
        let arguments = type_name.arguments.as_slice();
        match type_name.language_enum() {
            Some(LanguageEnum::Option) if arguments[0].reference_role.is_some() => {
                return Size::POINTER;
            }
            Some(_) => {
                let payloads = arguments.iter().map(|payload| self.size(payload));
                return enum_size(payloads.collect());
            }
            None => {}
        }
        match (type_name.name.as_str(), arguments) {
            ("Array", [element, capacity]) => {
                let element = self.size(element);
                Size { bytes: element.bytes.saturating_mul(count(capacity)), ..element }
            }
            ("Int", []) => Size::scalar(4),
            ("Bool", []) => Size::scalar(1),
            (name, _) => match primitive_type(name) {
                Some(PrimitiveType::Integer { width, .. } | PrimitiveType::Float { width }) => {
                    Size::scalar(u128::from(width.div_ceil(8)))
                }
                Some(PrimitiveType::Void) => Size::NONE,
                // A type parameter holds nothing yet; every other type of the language is a
                // handle.
                None if is_parameter(type_name) => Size::NONE,
                None => Size::POINTER,
            },
        }
    }

    fn storage_size(&mut self, storage: &Storage, substitution: &TypeSubstitution) -> Size {
        match storage {
            Storage::Fields { parts, packed: true, .. } => {
                let parts = parts.iter().map(|part| self.size(&substitution.apply(part)));
                let bytes = parts.fold(0, |sum: u128, part| sum.saturating_add(part.bytes));
                Size { bytes, alignment: 1 }
            }
            Storage::Fields { parts, alignment, .. } => {
                let fields = self.sequence_size(parts, substitution);
                Size { alignment: fields.alignment.max(u128::from(*alignment)), ..fields }.whole()
            }
            Storage::Variants(variants) => {
                let payloads = variants.iter().map(|parts| self.sequence_size(parts, substitution));
                enum_size(payloads.map(Size::whole).collect())
            }
        }
    }

    fn sequence_size(&mut self, parts: &[TypeName], substitution: &TypeSubstitution) -> Size {
        let parts = parts.iter().map(|part| self.size(&substitution.apply(part)));
        parts.fold(Size::NONE, Size::then)
    }
}

/// The size of an enum with these payloads: a tag, and the largest payload after it.
fn enum_size(payloads: Vec<Size>) -> Size {
    let payloads = payloads.into_iter().map(|payload| Size::TAG.then(payload).whole());
    payloads.fold(Size::TAG, |largest, one| Size {
        bytes: largest.bytes.max(one.bytes),
        alignment: largest.alignment.max(one.alignment),
    })
}

/// The number that `capacity` is: none yet for the parameter of a generic declaration.
fn count(capacity: &TypeName) -> u128 {
    if is_parameter(capacity) {
        return 0;
    }
    capacity.name.parse().expect("the capacity of a type that was accepted is a number")
}

fn is_parameter(type_name: &TypeName) -> bool {
    type_name.resolved_identity().is_some_and(DeclarationIdentity::is_type_parameter)
}
