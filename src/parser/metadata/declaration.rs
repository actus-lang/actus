use crate::ast::{MetaAttribute, TopLevelDecl};
use crate::lexer::{SourceSpan, TokenKind};
use crate::parser::roles::VerbPlace;
use crate::parser::{ParseError, ParseErrorCode, ParseErrorKind, Parser};

impl Parser {
    pub(in crate::parser) fn file_metadata_error(&self, metadata: &[MetaAttribute]) -> ParseError {
        let is_file_scope = |attribute: &MetaAttribute| {
            matches!(attribute, MetaAttribute::Limitless(crate::ast::LimitlessScope::File))
        };
        ParseError {
            code: ParseErrorCode::MetadataFileScopeNotAllowed,
            kind: ParseErrorKind::MetadataFileScopeNotAllowed,
            span: self.metadata_attribute_span(metadata, is_file_scope),
        }
    }

    /// REQ-COPY-0014: `meta copy` is the only attribute a pack accepts.
    pub(in crate::parser) fn parse_metadata_declaration(
        &mut self,
        metadata: Vec<MetaAttribute>,
        doc: Option<String>,
    ) -> Result<TopLevelDecl, ParseError> {
        self.validate_metadata_target(&metadata)?;
        let is_open = self.match_simple(TokenKind::Open);
        ensure_type_metadata_target(self, &metadata)?;
        if self.check_simple(&TokenKind::Verb) {
            return self.parse_metadata_verb(is_open, metadata, doc);
        }
        self.reject_intrinsic_metadata(&metadata)?;
        if self.check_simple(&TokenKind::Struct) {
            ensure_repr_type_metadata(self, &metadata)?;
            return Ok(TopLevelDecl::Struct(
                self.parse_struct_def_with_metadata(is_open, metadata, doc)?,
            ));
        }
        if self.check_simple(&TokenKind::Enum) {
            ensure_repr_type_metadata(self, &metadata)?;
            return Ok(TopLevelDecl::Enum(
                self.parse_enum_def_with_metadata(is_open, metadata, doc)?,
            ));
        }
        if self.check_simple(&TokenKind::Pack) {
            // `meta copy` is the only attribute a pack accepts (ADR-0124).
            if metadata.iter().any(|attribute| !matches!(attribute, MetaAttribute::Copy)) {
                return Err(ParseError {
                    code: ParseErrorCode::MetadataTargetNotAllowed,
                    kind: ParseErrorKind::MetadataTargetNotAllowed,
                    span: self.metadata_attribute_span(&metadata, |attribute| {
                        !matches!(attribute, MetaAttribute::Copy)
                    }),
                });
            }
            let mut pack = self.parse_pack_decl(is_open, doc)?;
            pack.metadata = metadata;
            return Ok(TopLevelDecl::Pack(pack));
        }
        if self.check_simple(&TokenKind::Unsafe) || self.check_simple(&TokenKind::Extern) {
            let verb = self.parse_external_verb(
                self.check_simple(&TokenKind::Unsafe),
                is_open,
                metadata,
                doc,
            )?;
            let must_use = self.must_use_span(&verb.metadata);
            ensure_must_use_return(&verb.metadata, verb.return_type.is_some(), must_use)?;
            return Ok(TopLevelDecl::ExternalVerb(verb));
        }
        Err(ParseError {
            code: ParseErrorCode::MetadataTargetNotAllowed,
            kind: ParseErrorKind::MetadataTargetNotAllowed,
            span: self.metadata_attribute_span(&metadata, |_| true),
        })
    }

    /// A verb with attributes: one with a body, or one that the language performs.
    fn parse_metadata_verb(
        &mut self,
        is_open: bool,
        metadata: Vec<MetaAttribute>,
        doc: Option<String>,
    ) -> Result<TopLevelDecl, ParseError> {
        let must_use = self.must_use_span(&metadata);
        if super::intrinsic::has_intrinsic(&metadata) {
            let verb = self.parse_intrinsic_verb(is_open, metadata, doc)?;
            ensure_must_use_return(&verb.metadata, verb.return_type.is_some(), must_use)?;
            return Ok(TopLevelDecl::ExternalVerb(verb));
        }
        let verb =
            self.parse_verb_with_metadata(VerbPlace::Module { is_open }, metadata.clone(), doc)?;
        ensure_must_use_return(&metadata, verb.return_type.is_some(), must_use)?;
        Ok(TopLevelDecl::Verb(verb))
    }

    fn validate_metadata_target(&self, metadata: &[MetaAttribute]) -> Result<(), ParseError> {
        if has_fault(metadata) && !has_test(metadata) {
            return Err(ParseError {
                code: ParseErrorCode::FaultRequiresTest,
                kind: ParseErrorKind::FaultRequiresTest,
                span: self.metadata_attribute_span(metadata, |attribute| {
                    matches!(attribute, MetaAttribute::Fault(_))
                }),
            });
        }
        if has_test_or_fault(metadata)
            && (self.check_simple(&TokenKind::Unsafe)
                || self.check_simple(&TokenKind::Extern)
                || super::intrinsic::has_intrinsic(metadata))
        {
            return Err(ParseError {
                code: ParseErrorCode::TestMetadataRequiresVerb,
                kind: ParseErrorKind::TestMetadataRequiresVerb,
                span: self.metadata_attribute_span(metadata, |attribute| {
                    matches!(attribute, MetaAttribute::Test | MetaAttribute::Fault(_))
                }),
            });
        }
        Ok(())
    }

    pub(super) fn metadata_span(&self) -> SourceSpan {
        self.peek().map(|token| token.span).unwrap_or(SourceSpan::new(0, 0))
    }
}

fn ensure_type_metadata_target(
    parser: &Parser,
    metadata: &[MetaAttribute],
) -> Result<(), ParseError> {
    let has_volatile =
        metadata.iter().any(|attribute| matches!(attribute, MetaAttribute::Volatile));
    let has_zero_on_drop =
        metadata.iter().any(|attribute| matches!(attribute, MetaAttribute::ZeroOnDrop));
    let is_type = parser.check_simple(&TokenKind::Struct)
        || parser.check_simple(&TokenKind::Enum)
        || parser.check_simple(&TokenKind::Pack);
    if ((has_volatile || has_zero_on_drop) && !parser.check_simple(&TokenKind::Struct))
        || (metadata.iter().any(|attribute| {
            matches!(
                attribute,
                MetaAttribute::Repr(_)
                    | MetaAttribute::Volatile
                    | MetaAttribute::ZeroOnDrop
                    | MetaAttribute::Copy
            )
        }) && !is_type)
    {
        let on_struct = parser.check_simple(&TokenKind::Struct);
        let span = parser.metadata_attribute_span(metadata, |attribute| match attribute {
            MetaAttribute::Volatile | MetaAttribute::ZeroOnDrop => !on_struct,
            MetaAttribute::Repr(_) | MetaAttribute::Copy => !is_type,
            _ => false,
        });
        return Err(ParseError {
            code: ParseErrorCode::MetadataTargetNotAllowed,
            kind: ParseErrorKind::MetadataTargetNotAllowed,
            span,
        });
    }
    Ok(())
}

impl Parser {
    fn must_use_span(&self, metadata: &[MetaAttribute]) -> SourceSpan {
        self.metadata_attribute_span(metadata, |attribute| {
            matches!(attribute, MetaAttribute::MustUse(_))
        })
    }
}

fn ensure_repr_type_metadata(
    parser: &Parser,
    metadata: &[MetaAttribute],
) -> Result<(), ParseError> {
    if metadata.iter().all(|attribute| {
        matches!(
            attribute,
            MetaAttribute::Repr(_)
                | MetaAttribute::Volatile
                | MetaAttribute::ZeroOnDrop
                | MetaAttribute::Copy
        )
    }) {
        return Ok(());
    }
    let span = parser.metadata_attribute_span(metadata, |attribute| {
        !matches!(
            attribute,
            MetaAttribute::Repr(_)
                | MetaAttribute::Volatile
                | MetaAttribute::ZeroOnDrop
                | MetaAttribute::Copy
        )
    });
    Err(ParseError {
        code: ParseErrorCode::MetadataTargetNotAllowed,
        kind: ParseErrorKind::MetadataTargetNotAllowed,
        span,
    })
}

fn has_test(metadata: &[MetaAttribute]) -> bool {
    metadata.iter().any(|attribute| matches!(attribute, MetaAttribute::Test))
}

fn has_fault(metadata: &[MetaAttribute]) -> bool {
    metadata.iter().any(|attribute| matches!(attribute, MetaAttribute::Fault(_)))
}

fn has_test_or_fault(metadata: &[MetaAttribute]) -> bool {
    metadata
        .iter()
        .any(|attribute| matches!(attribute, MetaAttribute::Test | MetaAttribute::Fault(_)))
}

fn ensure_must_use_return(
    metadata: &[MetaAttribute],
    has_return: bool,
    span: SourceSpan,
) -> Result<(), ParseError> {
    if metadata.iter().any(|attribute| matches!(attribute, MetaAttribute::MustUse(_)))
        && !has_return
    {
        return Err(ParseError {
            code: ParseErrorCode::MustUseRequiresReturn,
            kind: ParseErrorKind::MustUseRequiresReturn,
            span,
        });
    }
    Ok(())
}
