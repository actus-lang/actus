use crate::ast::{ExternalVerbDecl, IntrinsicVerb, MetaAttribute};
use crate::lexer::{SourceSpan, TokenKind};
use crate::parser::{ParseError, ParseErrorCode, ParseErrorKind, Parser};

impl Parser {
    /// REQ-TYPE-0043: `meta intrinsic("<name>")`. The name is resolved here, once: the
    /// declaration carries the action it names, and an unknown name is `E0029`.
    pub(super) fn parse_intrinsic_metadata(&mut self) -> Result<Vec<MetaAttribute>, ParseError> {
        self.expect_simple(TokenKind::LeftParen, "`(` after `intrinsic`")?;
        let token = self.advance_required("intrinsic name string")?;
        let name = match token.kind {
            TokenKind::StringLiteral(name) => name,
            found => {
                let expected = "an intrinsic name string";
                return Err(super::syntax::unexpected_metadata_token(expected, found, token.span));
            }
        };
        let intrinsic = IntrinsicVerb::parse(&name).ok_or(ParseError {
            code: ParseErrorCode::UnknownIntrinsic,
            kind: ParseErrorKind::UnknownIntrinsic { name },
            span: token.span,
        })?;
        self.expect_simple(TokenKind::RightParen, "`)` after intrinsic name")?;
        let _ = self.match_simple(TokenKind::Semicolon);
        Ok(vec![MetaAttribute::Intrinsic(intrinsic)])
    }

    /// REQ-TYPE-0044: an intrinsic verb ends with `;`. The language performs it, so a body is
    /// `E0030`.
    pub(super) fn parse_intrinsic_verb(
        &mut self,
        is_open: bool,
        metadata: Vec<MetaAttribute>,
        doc: Option<String>,
    ) -> Result<ExternalVerbDecl, ParseError> {
        let start = self.expect_keyword(TokenKind::Verb, "`verb`")?.span.start;
        let signature = self.parse_bodyless_signature()?;
        if self.check_simple(&TokenKind::LeftBrace) {
            return Err(ParseError {
                code: ParseErrorCode::IntrinsicVerbBody,
                kind: ParseErrorKind::IntrinsicVerbBody { name: signature.name },
                span: self.metadata_span(),
            });
        }
        let end = self.expect_simple(TokenKind::Semicolon, "`;`")?.span.end;
        let span = SourceSpan::new(start, end);
        let contract = self.parse_contract(doc.as_deref(), span)?;
        Ok(ExternalVerbDecl {
            is_open,
            doc,
            contract,
            unsafe_boundary: false,
            module_import: false,
            abi: None,
            metadata,
            name: signature.name,
            native_symbol: None,
            provider_namespace: None,
            generic_parameters: signature.generic_parameters,
            params: signature.params,
            return_type: signature.return_type,
            span,
            identity: None,
            instance: None,
        })
    }

    /// REQ-TYPE-0043: rejects `meta intrinsic` on a declaration that is not a verb of a module.
    pub(in crate::parser) fn reject_intrinsic_metadata(
        &self,
        metadata: &[MetaAttribute],
    ) -> Result<(), ParseError> {
        if !has_intrinsic(metadata) {
            return Ok(());
        }
        Err(ParseError {
            code: ParseErrorCode::MetadataTargetNotAllowed,
            kind: ParseErrorKind::MetadataTargetNotAllowed,
            span: self.metadata_attribute_span(metadata, |attribute| {
                matches!(attribute, MetaAttribute::Intrinsic(_))
            }),
        })
    }
}

pub(super) fn has_intrinsic(metadata: &[MetaAttribute]) -> bool {
    metadata.iter().any(|attribute| matches!(attribute, MetaAttribute::Intrinsic(_)))
}
