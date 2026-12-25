use crate::ast::{
    Argument, Expr, IntrinsicKind, PrimitiveType, Role, TypeName, lookup_call_intrinsic,
    lookup_intrinsic, primitive_type,
};
use crate::lexer::SourceSpan;

use crate::semantic::analyzer::Analyzer;
use crate::semantic::errors::{ArrayCopyError, SemanticError, SemanticErrorKind};
use crate::semantic::expression_types::{Handed, NodeYield, handed_value};

/// REQ-TYPE-0014, REQ-TYPE-0017: the intrinsic names `place`, `raw_slice` and `copy` and the
/// console names `print`, `eprint`, `println`, `eprintln` and `flush` are reserved for every
/// top-level verb, like the other intrinsic names.
pub(in crate::semantic) fn is_reserved_name(name: &str) -> bool {
    matches!(name, "allocate" | "place" | "raw_slice") || lookup_intrinsic(name).is_some()
}

impl Analyzer {
    pub(in crate::semantic) fn visit_intrinsic_call(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<Option<Handed>, SemanticError> {
        self.visit_intrinsic_call_with_types(callee, arguments, span, &[])
    }

    pub(in crate::semantic) fn visit_intrinsic_call_with_types(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        span: SourceSpan,
        generic_arguments: &[TypeName],
    ) -> Result<Option<Handed>, SemanticError> {
        let Some(kind) = lookup_call_intrinsic(callee) else { return Ok(None) };
        self.dispatch_intrinsic(kind, callee, arguments, span, generic_arguments).map(Some)
    }

    fn dispatch_intrinsic(
        &mut self,
        kind: IntrinsicKind,
        callee: &str,
        arguments: &[Argument],
        span: SourceSpan,
        generic_arguments: &[TypeName],
    ) -> Result<Handed, SemanticError> {
        match kind {
            IntrinsicKind::Append => {
                self.validate_append(arguments, callee, span).map(|()| made("Int", span))
            }
            IntrinsicKind::BufferLength => {
                self.validate_buffer_length(arguments, callee, span).map(|()| made("Int", span))
            }
            IntrinsicKind::Crc32 => {
                self.validate_crc32(arguments, callee, span).map(|()| made("Int", span))
            }
            IntrinsicKind::Crc32Matches => {
                self.validate_crc32_matches(arguments, callee, span).map(|()| made("Int", span))
            }
            IntrinsicKind::ValidateFixedFrame => {
                self.validate_fixed_frame(arguments, callee, span).map(|()| made("Int", span))
            }
            IntrinsicKind::Copy => self.validate_copy(arguments, callee, span),
            IntrinsicKind::Print
            | IntrinsicKind::Eprint
            | IntrinsicKind::Println
            | IntrinsicKind::Eprintln => {
                self.validate_print(callee, arguments, span).map(|()| Some(NodeYield::Nothing))
            }
            IntrinsicKind::Drop | IntrinsicKind::Flush => {
                unreachable!("call lookup excludes statement intrinsics and `flush`")
            }
            IntrinsicKind::SizeOf => {
                self.validate_size_of(callee, arguments, generic_arguments, span)
            }
            IntrinsicKind::AlignOf => {
                self.validate_align_of(callee, arguments, generic_arguments, span)
            }
        }
    }

    /// REQ-OWN-0011: `append` takes its buffer with `ins`, which a `case` guard being analysed
    /// is told. REQ-VIEW-0014: it changes no buffer that a field or an element only observes.
    fn validate_append(
        &mut self,
        arguments: &[Argument],
        callee: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let arguments = self.bind_intrinsic_arguments(callee, arguments, span)?;
        let handle = &arguments[0].expression;
        let parameters = IntrinsicKind::Append.spec().parameters;
        if !self.is_owner_argument(handle)
            || self.expression_type(handle) != Some(crate::ast::BuiltinType::Buffer)
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidArgumentRole {
                    callee: callee.to_owned(),
                    parameter: parameters[0].to_owned(),
                },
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
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let arguments = self.bind_intrinsic_arguments(callee, arguments, span)?;
        let buffer = &arguments[0].expression;
        if self.expression_type(buffer) != Some(crate::ast::BuiltinType::Buffer)
            || !self.is_readable_owner(buffer)
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidIntrinsicArgument {
                    callee: callee.to_owned(),
                    parameter: "buffer".to_owned(),
                },
                span: expression_span(buffer),
            });
        }
        Ok(())
    }

    fn validate_size_of(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        generic_arguments: &[TypeName],
        span: SourceSpan,
    ) -> Result<Handed, SemanticError> {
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
        self.validate_type_reference(&region_of(type_name, span))?;
        let size = TypeName::builtin("u64", Vec::new(), None, span);
        Ok(self.call_makes(span, size))
    }

    fn validate_align_of(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        generic_arguments: &[TypeName],
        span: SourceSpan,
    ) -> Result<Handed, SemanticError> {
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
        self.validate_type_reference(&region_of(type_name, span))?;
        let size = TypeName::builtin("u64", Vec::new(), None, span);
        Ok(self.call_makes(span, size))
    }

    fn validate_crc32(
        &mut self,
        arguments: &[Argument],
        callee: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let arguments = self.bind_intrinsic_arguments(callee, arguments, span)?;
        let buffer = &arguments[0].expression;
        if self.expression_type(buffer) != Some(crate::ast::BuiltinType::Buffer)
            || !self.is_readable_owner(buffer)
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidIntrinsicArgument {
                    callee: callee.to_owned(),
                    parameter: "buffer".to_owned(),
                },
                span: expression_span(buffer),
            });
        }
        for argument in &arguments[1..] {
            if !self.is_integer_expression(&argument.expression) {
                return Err(SemanticError {
                    kind: SemanticErrorKind::InvalidIntrinsicArgument {
                        callee: callee.to_owned(),
                        parameter: "range".to_owned(),
                    },
                    span: expression_span(&argument.expression),
                });
            }
        }
        Ok(())
    }

    fn validate_crc32_matches(
        &mut self,
        arguments: &[Argument],
        callee: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let arguments = self.bind_intrinsic_arguments(callee, arguments, span)?;
        let buffer = &arguments[0].expression;
        if self.expression_type(buffer) != Some(crate::ast::BuiltinType::Buffer)
            || !self.is_readable_owner(buffer)
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidIntrinsicArgument {
                    callee: callee.to_owned(),
                    parameter: "buffer".to_owned(),
                },
                span: expression_span(buffer),
            });
        }
        if arguments[1..].iter().any(|argument| !self.is_integer_expression(&argument.expression)) {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidIntrinsicArgument {
                    callee: callee.to_owned(),
                    parameter: "range".to_owned(),
                },
                span,
            });
        }
        Ok(())
    }

    fn validate_fixed_frame(
        &mut self,
        arguments: &[Argument],
        callee: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let arguments = self.bind_intrinsic_arguments(callee, arguments, span)?;
        let buffer = &arguments[0].expression;
        if self.expression_type(buffer) != Some(crate::ast::BuiltinType::Buffer)
            || !self.is_readable_owner(buffer)
            || arguments[1..]
                .iter()
                .any(|argument| !self.is_integer_expression(&argument.expression))
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidIntrinsicArgument {
                    callee: callee.to_owned(),
                    parameter: "frame".to_owned(),
                },
                span,
            });
        }
        Ok(())
    }

    fn is_integer_expression(&self, expression: &Expr) -> bool {
        if matches!(expression, Expr::Integer { .. }) {
            return true;
        }
        self.expression_type_name(expression).is_some_and(|name| {
            primitive_type(&name)
                .is_some_and(|primitive| matches!(primitive, PrimitiveType::Integer { .. }))
        })
    }

    /// REQ-COPY-0003: the written copy duplicates a value of a copy type. REQ-COPY-0006: its
    /// argument must be an `abs` view. REQ-COPY-0004, REQ-COPY-0005, REQ-COPY-0007: a type that is
    /// not a copy type, such as a buffer or any type with a cleanup obligation, is rejected
    /// (REQ-DIAG-0002).
    /// REQ-COPY-0015, REQ-COPY-0024, REQ-COPY-0025: a pack that is not `meta copy` is rejected and
    /// an array is a copy type when its elements are. REQ-COPY-0020, REQ-COPY-0021, REQ-COPY-0022:
    /// the copy of a scalar is an owned value. REQ-COPY-0028: a scalar needs no `abs` to be copied.
    fn validate_copy(
        &mut self,
        arguments: &[Argument],
        callee: &str,
        span: SourceSpan,
    ) -> Result<Handed, SemanticError> {
        let arguments = self.bind_intrinsic_arguments(callee, arguments, span)?;
        let argument = arguments[0];
        let scalar_value = self.scalar_value_fits(Some(&Role::Abs), argument);
        if !scalar_value
            && (argument.role != Some(Role::Abs) || !self.is_readable_owner(&argument.expression))
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidArgumentRole {
                    callee: callee.to_owned(),
                    parameter: IntrinsicKind::Copy.spec().parameters[0].to_owned(),
                },
                span: expression_span(&argument.expression),
            });
        }
        let type_name = self.expression_type_name(&argument.expression);
        // An array of copy types is a copy type (ADR-0124); its type carries the
        // element type and the capacity, which the copy keeps.
        let array_type = self
            .resolved_type_name(&argument.expression)
            .filter(|resolved| resolved.name == "Array" && self.type_is_copy(resolved));
        let copyable = array_type.is_some()
            || type_name.as_deref().is_some_and(|name| self.named_type_is_copy_operand(name));
        if !copyable {
            let resolved = self.resolved_type_name(&argument.expression);
            let array = resolved.filter(|resolved| resolved.is_language_type("Array"));
            let element = array.and_then(|array| array.arguments.into_iter().next());
            let kind = match element {
                Some(element) => {
                    let element = crate::semantic::analyzer::canonical_type_name(&element);
                    SemanticErrorKind::ArrayCopy(Box::new(ArrayCopyError::Elements { element }))
                }
                None => SemanticErrorKind::InvalidIntrinsicArgument {
                    callee: callee.to_owned(),
                    parameter: IntrinsicKind::Copy.spec().parameters[0].to_owned(),
                },
            };
            return Err(SemanticError { kind, span: expression_span(&argument.expression) });
        }
        let copied = self.copied_type(&argument.expression, type_name.as_deref(), array_type, span);
        Ok(copied.and_then(|copied| self.call_makes(span, copied)))
    }

    /// The type of the copy of `operand`, whose type is spelled `name` and is `array` when it is
    /// an array of copy types: the type of the operand, including the type arguments of a generic
    /// `meta copy` declaration.
    /// REQ-CG-0049, REQ-TYPE-0047: the copy has the type of the operand with the identity that
    /// the operand has, so a number of a `Numeric` type parameter (REQ-COPY-0032) is the
    /// parameter, also when an operator computes the operand. An operand without an identity of that name has the
    /// builtin type that the name spells when it is in the one list; a name outside the list
    /// is never made a builtin type.
    fn copied_type(
        &self,
        operand: &Expr,
        name: Option<&str>,
        array: Option<TypeName>,
        span: SourceSpan,
    ) -> Option<TypeName> {
        let head = name.and_then(|name| name.split('[').next()).unwrap_or("");
        let aggregate = self.struct_types.contains_key(head)
            || self.enum_types.contains_key(head)
            || self.pack_types.contains_key(head);
        let declared = aggregate.then(|| self.resolved_type_name(operand)).flatten();
        declared.or(array).or_else(|| {
            let name = name?;
            let held = self.resolved_type_name(operand);
            let same =
                |held: &TypeName| crate::semantic::analyzer::canonical_type_name(held) == name;
            match held {
                Some(held) if same(&held) => Some(TypeName { reference_role: None, span, ..held }),
                _ if crate::ast::names_builtin_type(name) => {
                    Some(TypeName::builtin(name, Vec::new(), None, span))
                }
                held => held.map(|held| TypeName { reference_role: None, span, ..held }),
            }
        })
    }

    fn require_append_byte_type(
        &self,
        callee: &str,
        parameter: &str,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        let is_integer = self.expression_type_name(expression).is_some_and(|name| {
            name == "Int"
                || primitive_type(&name)
                    .is_some_and(|primitive| matches!(primitive, PrimitiveType::Integer { .. }))
        });
        if is_integer {
            return Ok(());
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

fn expression_span(expression: &Expr) -> SourceSpan {
    match expression {
        Expr::Identifier { span, .. }
        | Expr::Integer { span, .. }
        | Expr::BoolLiteral { span, .. }
        | Expr::BufferLiteral { span, .. }
        | Expr::FloatLiteral { span, .. }
        | Expr::StringLiteral { span, .. }
        | Expr::Grouping { span, .. }
        | Expr::Unary { span, .. }
        | Expr::Cast { span, .. }
        | Expr::Binary { span, .. }
        | Expr::Borrow { span, .. }
        | Expr::Try { span, .. }
        | Expr::Call { span, .. }
        | Expr::DottedCall { span, .. }
        | Expr::Constructor { span, .. }
        | Expr::StructLit { span, .. }
        | Expr::FieldAccess { span, .. }
        | Expr::Index { span, .. }
        | Expr::Case { span, .. }
        | Expr::If { span, .. } => *span,
    }
}

/// The value of the type `name` of the language that the call at `span` makes.
fn made(name: &str, span: SourceSpan) -> Handed {
    handed_value(&TypeName::builtin(name, Vec::new(), None, span))
}

/// A type that needs the size of `element`, like the intrinsics that ask for it (REQ-TYPE-0048).
fn region_of(element: TypeName, span: SourceSpan) -> TypeName {
    TypeName::builtin("Region", vec![element], None, span)
}
