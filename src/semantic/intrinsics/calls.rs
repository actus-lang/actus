use crate::ast::{
    Argument, Expr, HeldType, Holding, IntrinsicKind, Role, TypeName, lookup_intrinsic,
};
use crate::lexer::SourceSpan;

use crate::semantic::analyzer::{Analyzer, JudgedNode, expression_span};
use crate::semantic::errors::{ArrayCopyError, SemanticError, SemanticErrorKind};
use crate::semantic::expression_types::{Handed, NodeYield, handed_value};
use crate::semantic::resolutions::LanguageAction;
use crate::semantic::types::canonical_type_name;

/// REQ-TYPE-0014, REQ-TYPE-0017: the intrinsic names `place`, `raw_slice` and `copy` and the
/// console names `print`, `eprint`, `println`, `eprintln` and `flush` are reserved for every
/// top-level verb, like the other intrinsic names.
pub(in crate::semantic) fn is_reserved_name(name: &str) -> bool {
    matches!(name, "allocate" | "place" | "raw_slice") || lookup_intrinsic(name).is_some()
}

impl Analyzer {
    /// Judges the call of the intrinsic `kind`, which the call names as `callee`.
    /// REQ-TYPE-0105
    pub(in crate::semantic) fn visit_intrinsic_call(
        &mut self,
        kind: IntrinsicKind,
        callee: &str,
        arguments: &[Argument],
        call: JudgedNode,
        generic_arguments: &[TypeName],
    ) -> Result<Handed, SemanticError> {
        let span = call.span;
        match kind {
            IntrinsicKind::Append => {
                self.validate_append(arguments, callee, call).map(|()| made("Int", span))
            }
            IntrinsicKind::BufferLength => {
                self.validate_buffer_length(arguments, callee, call).map(|()| made("Int", span))
            }
            // A checksum goes up to 2^32 - 1, which no `Int` holds.
            IntrinsicKind::Crc32 => {
                self.validate_crc32(kind, arguments, call).map(|()| made("i64", span))
            }
            IntrinsicKind::Crc32Matches => {
                self.validate_crc32(kind, arguments, call).map(|()| made("Int", span))
            }
            IntrinsicKind::ValidateFixedFrame => {
                self.validate_fixed_frame(arguments, callee, call).map(|()| made("Int", span))
            }
            IntrinsicKind::Copy => self.validate_copy(arguments, callee, call),
            IntrinsicKind::Print
            | IntrinsicKind::Eprint
            | IntrinsicKind::Println
            | IntrinsicKind::Eprintln => {
                self.validate_print(callee, arguments, call).map(|()| Some(NodeYield::Nothing))
            }
            IntrinsicKind::Drop | IntrinsicKind::Flush => {
                unreachable!("call lookup excludes statement intrinsics and `flush`")
            }
            IntrinsicKind::SizeOf => {
                self.validate_size_of(callee, arguments, generic_arguments, call)
            }
            IntrinsicKind::AlignOf => {
                self.validate_align_of(callee, arguments, generic_arguments, call)
            }
        }
    }

    /// REQ-OWN-0011: `append` takes its buffer with `ins`, which a `case` guard being analysed
    /// is told. REQ-OWN-0130: it is lent the places that a verb with `ins` is. REQ-VIEW-0014: it
    /// changes no buffer that a field or an element only observes.
    fn validate_append(
        &mut self,
        arguments: &[Argument],
        callee: &str,
        call: JudgedNode,
    ) -> Result<(), SemanticError> {
        let arguments = self.bind_intrinsic_arguments(callee, arguments, call)?;
        let handle = &arguments[0].expression;
        let parameters = IntrinsicKind::Append.spec().parameters;
        if !self.is_exclusive_owner(handle) || !self.is_buffer(handle) {
            return Err(SemanticError {
                kind: SemanticErrorKind::invalid_argument_role(callee, parameters[0]),
                span: expression_span(handle),
            });
        }
        self.reject_change_through_view(handle, expression_span(handle))?;
        self.reject_write_to_pending_place(handle, "", expression_span(handle))?;
        self.note_guard_intrinsic_loan(handle, expression_span(handle));
        self.require_append_byte_type(callee, parameters[1], &arguments[1].expression)?;
        Ok(())
    }

    fn validate_buffer_length(
        &mut self,
        arguments: &[Argument],
        callee: &str,
        call: JudgedNode,
    ) -> Result<(), SemanticError> {
        let arguments = self.bind_intrinsic_arguments(callee, arguments, call)?;
        self.validate_observed_buffer(IntrinsicKind::BufferLength, arguments[0], call.span)
    }

    /// Judges the buffer that the action `kind` at `span` observes: a place of the type `Buffer`
    /// that a participant still holds when the action acts, or a buffer that nothing holds and that
    /// ends after the action, itself or with the value that it is a part of. The call writes the
    /// role of such a buffer, as the call of a verb does.
    /// REQ-OWN-0105, REQ-OWN-0130, REQ-OWN-0131, REQ-OWN-0140
    fn validate_observed_buffer(
        &mut self,
        kind: IntrinsicKind,
        observed: &Argument,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let callee = kind.spec().name;
        let buffer = &observed.expression;
        if kind.observes_new_buffer() && self.is_buffer(buffer) && self.yields_fresh_owner(buffer) {
            if observed.role != Some(Role::Abs) {
                return Err(SemanticError {
                    kind: SemanticErrorKind::invalid_argument_role(callee, "buffer"),
                    span: expression_span(buffer),
                });
            }
            self.release_observed(buffer.ungrouped(), span);
            return Ok(());
        }
        if !self.is_buffer(buffer) || self.root_binding_index(buffer).is_none() {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidIntrinsicArgument {
                    callee: callee.to_owned(),
                    parameter: "buffer".to_owned(),
                },
                span: expression_span(buffer),
            });
        }
        self.ensure_buffer_held(callee, buffer)
    }

    /// Rejects an action that observes the buffer at the place `buffer` when an argument of the
    /// same call handed the place over, as a verb with `abs` is rejected (`E1016`).
    /// REQ-OWN-0131
    pub(in crate::semantic) fn ensure_buffer_held(
        &self,
        callee: &str,
        buffer: &Expr,
    ) -> Result<(), SemanticError> {
        if self.is_readable_owner(buffer) {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::invalid_argument_role(callee, "buffer"),
            span: expression_span(buffer),
        })
    }

    fn validate_size_of(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        generic_arguments: &[TypeName],
        call: JudgedNode,
    ) -> Result<Handed, SemanticError> {
        let span = call.span;
        if !arguments.is_empty() {
            return Err(SemanticError {
                kind: SemanticErrorKind::WrongArgumentCount { callee: callee.to_owned() },
                span,
            });
        }
        let Some(type_name) = generic_arguments.first().cloned() else {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidIntrinsicArgument {
                    callee: callee.to_owned(),
                    parameter: "type".to_owned(),
                },
                span,
            });
        };
        let measured = self.compared_type(&type_name);
        self.validate_type_reference(&region_of(type_name, span))?;
        if let Some(measured) = measured {
            self.record_action(call.id, LanguageAction::SizeOf(measured), &[], arguments);
        }
        let size = TypeName::builtin("u64", Vec::new(), None, span);
        Ok(handed_value(&size))
    }

    fn validate_align_of(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        generic_arguments: &[TypeName],
        call: JudgedNode,
    ) -> Result<Handed, SemanticError> {
        let span = call.span;
        if !arguments.is_empty() {
            return Err(SemanticError {
                kind: SemanticErrorKind::WrongArgumentCount { callee: callee.to_owned() },
                span,
            });
        }
        let Some(type_name) = generic_arguments.first().cloned() else {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidIntrinsicArgument {
                    callee: callee.to_owned(),
                    parameter: "type".to_owned(),
                },
                span,
            });
        };
        let measured = self.compared_type(&type_name);
        self.validate_type_reference(&region_of(type_name, span))?;
        if let Some(measured) = measured {
            self.record_action(call.id, LanguageAction::AlignOf(measured), &[], arguments);
        }
        let size = TypeName::builtin("u64", Vec::new(), None, span);
        Ok(handed_value(&size))
    }

    /// Judges the buffer and the numbers of `crc32` and of `crc32_matches`, which takes the number
    /// that it compares too.
    /// REQ-TYPE-0086: each number is judged by its type, and every integer is one. REQ-TYPE-0091: a
    /// literal without a suffix is an `Int` and has to be one.
    fn validate_crc32(
        &mut self,
        kind: IntrinsicKind,
        arguments: &[Argument],
        call: JudgedNode,
    ) -> Result<(), SemanticError> {
        let callee = kind.spec().name;
        let arguments = self.bind_intrinsic_arguments(callee, arguments, call)?;
        self.validate_observed_buffer(kind, arguments[0], call.span)?;
        for argument in &arguments[1..] {
            if !self.gives_integer(&argument.expression) {
                return Err(SemanticError {
                    kind: SemanticErrorKind::InvalidIntrinsicArgument {
                        callee: callee.to_owned(),
                        parameter: "range".to_owned(),
                    },
                    span: expression_span(&argument.expression),
                });
            }
            self.validate_default_integer_literal(&argument.expression)?;
        }
        Ok(())
    }

    /// REQ-TYPE-0086, REQ-TYPE-0091: every number of the frame is judged by its type, as the range
    /// of `crc32` is.
    fn validate_fixed_frame(
        &mut self,
        arguments: &[Argument],
        callee: &str,
        call: JudgedNode,
    ) -> Result<(), SemanticError> {
        let arguments = self.bind_intrinsic_arguments(callee, arguments, call)?;
        let buffer = &arguments[0].expression;
        if !self.is_buffer(buffer)
            || self.root_binding_index(buffer).is_none()
            || !arguments[1..].iter().all(|argument| self.gives_integer(&argument.expression))
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidIntrinsicArgument {
                    callee: callee.to_owned(),
                    parameter: "frame".to_owned(),
                },
                span: call.span,
            });
        }
        for argument in &arguments[1..] {
            self.validate_default_integer_literal(&argument.expression)?;
        }
        self.ensure_buffer_held(callee, buffer)
    }

    /// Whether `expression` gives a number of an integer type, whatever form computed it.
    fn gives_integer(&self, expression: &Expr) -> bool {
        self.type_of(expression).is_some_and(HeldType::is_integer)
    }

    /// REQ-COPY-0003: the written copy duplicates a value of a copy type. REQ-COPY-0006: its
    /// argument must be an `abs` view. REQ-COPY-0004, REQ-COPY-0005, REQ-COPY-0007: a type that is
    /// not a copy type, such as a buffer or any type with a cleanup obligation, is rejected
    /// (REQ-DIAG-0002).
    /// REQ-COPY-0015, REQ-COPY-0024, REQ-COPY-0025: a pack that is not `meta copy` is rejected and
    /// an array is a copy type when its elements are. REQ-COPY-0020, REQ-COPY-0021, REQ-COPY-0022:
    /// the copy of a scalar is an owned value. REQ-COPY-0028: a scalar needs no `abs` to be copied.
    /// REQ-TYPE-0091: a literal without a suffix is an `Int`.
    fn validate_copy(
        &mut self,
        arguments: &[Argument],
        callee: &str,
        call: JudgedNode,
    ) -> Result<Handed, SemanticError> {
        let arguments = self.bind_intrinsic_arguments(callee, arguments, call)?;
        let argument = arguments[0];
        let scalar_value = self.value_fits(Some(&Role::Abs), argument);
        if !scalar_value
            && (argument.role != Some(Role::Abs) || !self.is_readable_owner(&argument.expression))
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::invalid_argument_role(
                    callee,
                    IntrinsicKind::Copy.spec().parameters[0],
                ),
                span: expression_span(&argument.expression),
            });
        }
        // A part whose slot is written with `abs`, like the field of a `Hold[abs Page]`, is held by
        // another owner: its type is the view, which is no copy type.
        let held = self.type_of(&argument.expression);
        let held = held.filter(|held| held.holding == Holding::Owned);
        let Some(copied) = held.map(|held| self.copy_of(held, call.span)) else {
            return Err(uncopied(None, &argument.expression));
        };
        if !self.type_is_copy(&copied) {
            return Err(uncopied(Some(copied), &argument.expression));
        }
        self.validate_default_integer_literal(&argument.expression)?;
        Ok(handed_value(&copied))
    }

    /// The type of the copy of a participant of the type `held`: the same declaration with the
    /// same slots, as a value of its own that owns itself.
    /// REQ-CG-0049, REQ-TYPE-0047, REQ-COPY-0020
    fn copy_of(&self, held: HeldType, span: SourceSpan) -> TypeName {
        TypeName { reference_role: None, ..self.spelled(held, span) }
    }

    /// REQ-TYPE-0086: the byte is a number of any integer type. REQ-TYPE-0091: a literal without a
    /// suffix is an `Int`.
    fn require_append_byte_type(
        &self,
        callee: &str,
        parameter: &str,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        if self.gives_integer(expression) {
            return self.validate_default_integer_literal(expression);
        }
        Err(SemanticError {
            kind: SemanticErrorKind::InvalidIntrinsicArgument {
                callee: callee.to_owned(),
                parameter: parameter.to_owned(),
            },
            span: expression_span(expression),
        })
    }
}

/// The fault of a written copy of `value`, whose type `found` is no copy type. An array names the
/// type of its elements, which it is copied by.
/// REQ-COPY-0004, REQ-COPY-0025
fn uncopied(found: Option<TypeName>, value: &Expr) -> SemanticError {
    let array = found.filter(|found| found.is_language_type("Array"));
    let kind = match array.and_then(|array| array.arguments.into_iter().next()) {
        Some(element) => {
            let element = canonical_type_name(&element);
            SemanticErrorKind::ArrayCopy(Box::new(ArrayCopyError::Elements { element }))
        }
        None => SemanticErrorKind::InvalidIntrinsicArgument {
            callee: "copy".to_owned(),
            parameter: IntrinsicKind::Copy.spec().parameters[0].to_owned(),
        },
    };
    SemanticError { kind, span: expression_span(value) }
}

/// The value of the type `name` of the language that the call at `span` makes.
fn made(name: &str, span: SourceSpan) -> Handed {
    handed_value(&TypeName::builtin(name, Vec::new(), None, span))
}

/// A type that needs the size of `element`, like the intrinsics that ask for it (REQ-TYPE-0048).
fn region_of(element: TypeName, span: SourceSpan) -> TypeName {
    TypeName::builtin("Region", vec![element], None, span)
}
