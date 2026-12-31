use crate::ast::{Block, CompoundAssignmentOp, Expr, ForBinding, Place, Role, Stmt};
use crate::lexer::{SourceSpan, Token, TokenKind};

use super::{ParseError, ParseErrorCode, ParseErrorKind, Parser, ReturnSyntaxFault};
use crate::parser::spans::expression_span;
use crate::parser::state::identifier_text;

impl Parser {
    pub(super) fn parse_block(&mut self) -> Result<Block, ParseError> {
        self.parse_block_with_statement_conditionals(true)
    }

    pub(super) fn parse_block_with_statement_conditionals(
        &mut self,
        allow_statement_conditionals: bool,
    ) -> Result<Block, ParseError> {
        self.parse_block_with_options(allow_statement_conditionals, false)
    }

    pub(super) fn parse_expression_block(&mut self) -> Result<Block, ParseError> {
        self.parse_block_with_options(false, true)
    }

    fn parse_block_with_options(
        &mut self,
        allow_statement_conditionals: bool,
        allow_implicit_final_expression: bool,
    ) -> Result<Block, ParseError> {
        let start = self.expect_simple(TokenKind::LeftBrace, "`{`")?.span.start;
        let mut statements = Vec::new();
        while !self.check_simple(&TokenKind::RightBrace) {
            if self.at_end() {
                return Err(self.error_at_current("`}`"));
            }
            self.skip_doc_strings();
            if self.check_simple(&TokenKind::RightBrace) {
                break;
            }
            statements.push(self.parse_statement_with_options(
                allow_statement_conditionals,
                allow_implicit_final_expression,
            )?);
        }
        let end = self.expect_simple(TokenKind::RightBrace, "`}`")?.span.end;
        Ok(Block { statements, span: SourceSpan::new(start, end), id: self.node_id() })
    }

    pub(super) fn parse_statement(&mut self) -> Result<Stmt, ParseError> {
        self.parse_statement_with_options(true, false)
    }

    fn parse_statement_with_options(
        &mut self,
        allow_statement_conditionals: bool,
        allow_implicit_final_expression: bool,
    ) -> Result<Stmt, ParseError> {
        if self.check_simple(&TokenKind::LeftBrace) {
            return Ok(Stmt::Block(self.parse_block()?));
        }
        if self.match_simple(TokenKind::Loop) {
            return Ok(Stmt::Loop(self.parse_block()?));
        }
        if self.match_simple(TokenKind::For) {
            return self.parse_for_range_statement();
        }
        if self.match_simple(TokenKind::Repeat) {
            return self.parse_for_range_statement();
        }
        if self.check_simple(&TokenKind::If)
            && (allow_statement_conditionals || !self.yields_the_value_of_its_block())
        {
            self.match_simple(TokenKind::If);
            let statement = self.parse_if_statement(self.previous().span)?;
            self.match_simple(TokenKind::Semicolon);
            return Ok(statement);
        }
        if self.check_role(&TokenKind::Erg)
            || self.check_role(&TokenKind::Abs)
            || self.check_role(&TokenKind::Ins)
        {
            return self.parse_owner_declaration();
        }
        if self.match_simple(TokenKind::Return) {
            return self.parse_return_statement();
        }
        if self.match_simple(TokenKind::Break) {
            return self.parse_loop_control_statement(true);
        }
        if self.match_simple(TokenKind::Continue) {
            return self.parse_loop_control_statement(false);
        }
        if self.match_simple(TokenKind::Drop) {
            return self.parse_drop_statement();
        }
        // `while` is an ordinary identifier to the lexer; a statement that starts with it and then
        // fails to parse is another language's loop, not a malformed expression.
        let foreign_loop = self.foreign_loop_keyword();
        let statement = self.parse_expression().and_then(|expression| {
            self.parse_expression_statement(expression, allow_implicit_final_expression)
        });
        match (statement, foreign_loop) {
            (Err(_), Some(error)) => Err(error),
            (statement, _) => statement,
        }
    }

    /// Whether the `if` at the cursor, in a block that has a value, is written
    /// as an expression: the value of the block, or the start of a longer
    /// expression. Any other `if` there is a statement, as it is in the body
    /// of a verb.
    /// REQ-PARSE-0007
    fn yields_the_value_of_its_block(&mut self) -> bool {
        let start = self.cursor;
        if let Some(yields) = self.value_ifs.get(&start) {
            return *yields;
        }
        let header = self.block_header;
        let yields = match self.parse_expression() {
            Ok(Expr::If { .. }) => {
                self.match_simple(TokenKind::Semicolon);
                self.check_simple(&TokenKind::RightBrace)
            }
            // What is wrong with the `if` is reported where it is parsed.
            Ok(_) | Err(_) => true,
        };
        (self.cursor, self.block_header) = (start, header);
        self.value_ifs.insert(start, yields);
        yields
    }

    fn foreign_loop_keyword(&self) -> Option<ParseError> {
        let Some(Token { kind: TokenKind::Identifier(name), span }) = self.peek() else {
            return None;
        };
        let continues_identifier = self.tokens.get(self.cursor + 1).is_none_or(|next| {
            matches!(
                next.kind,
                TokenKind::Equals | TokenKind::Dot | TokenKind::LeftBracket | TokenKind::Semicolon
            )
        });
        (name == "while" && !continues_identifier).then(|| ParseError {
            code: ParseErrorCode::UnknownKeyword,
            kind: ParseErrorKind::ForeignLoopKeyword { name: name.clone() },
            span: *span,
        })
    }

    fn parse_for_range_statement(&mut self) -> Result<Stmt, ParseError> {
        let start = self.previous().span.start;
        let role_token = self.advance_required("loop binding role")?;
        let role = match role_token.kind {
            TokenKind::Erg => Role::Erg,
            TokenKind::Abs => Role::Abs,
            TokenKind::Ins => Role::Ins,
            found => {
                return Err(ParseError {
                    code: ParseErrorCode::UnexpectedToken,
                    kind: ParseErrorKind::UnexpectedToken {
                        expected: "`erg`, `abs`, or `ins` loop binding role".to_owned(),
                        found,
                    },
                    span: role_token.span,
                });
            }
        };
        let name_token = self.take_identifier("loop binding name")?;
        let name = identifier_text(&name_token.kind);
        let written_type =
            if self.match_simple(TokenKind::Colon) { Some(self.parse_type_name()?) } else { None };
        let ty = written_type.as_ref().map(crate::ast::TypeName::spelling);
        self.expect_simple(TokenKind::In, "`in`")?;
        let range_start = self.parse_header_expression()?;
        let binding = ForBinding {
            role,
            name,
            ty,
            written_type,
            span: SourceSpan::new(role_token.span.start, name_token.span.end),
            id: self.node_id(),
        };
        if self.match_simple(TokenKind::DotDot) {
            let range_end = self.parse_header_expression()?;
            let body = self.parse_block()?;
            let span = SourceSpan::new(start, body.span.end);
            return Ok(Stmt::ForRange {
                binding,
                start: range_start,
                end: Box::new(range_end),
                body,
                span,
                id: self.node_id(),
            });
        }
        let body = self.parse_block()?;
        let span = SourceSpan::new(start, body.span.end);
        Ok(Stmt::ForArray { binding, collection: range_start, body, span, id: self.node_id() })
    }

    fn parse_expression_statement(
        &mut self,
        expression: Expr,
        allow_implicit_final_expression: bool,
    ) -> Result<Stmt, ParseError> {
        if self.match_simple(TokenKind::Equals) {
            return self.parse_assignment(expression);
        }
        if let Some(operator) = self.match_compound_assignment() {
            return self.parse_compound_assignment(expression, operator);
        }
        if allow_implicit_final_expression {
            let span = expression_span(&expression);
            if self.check_simple(&TokenKind::RightBrace) {
                return Ok(Stmt::Expression { expression, span, id: self.node_id() });
            }
            if self.match_simple(TokenKind::Semicolon) {
                if self.check_simple(&TokenKind::RightBrace) {
                    return Ok(Stmt::Expression { expression, span, id: self.node_id() });
                }
                return Ok(Stmt::Expression {
                    expression,
                    span: SourceSpan::new(span.start, self.previous().span.end),
                    id: self.node_id(),
                });
            }
        }
        if let Some(token) = self
            .peek()
            .filter(|token| self.verb_returns_value && token.kind == TokenKind::RightBrace)
        {
            return Err(ParseError {
                code: ParseErrorCode::UnexpectedToken,
                kind: ParseErrorKind::Return(ReturnSyntaxFault::ValueWithoutReturn),
                span: token.span,
            });
        }
        let start = expression_span(&expression).start;
        let end = self.expect_simple(TokenKind::Semicolon, "`;`")?.span.end;
        Ok(Stmt::Expression { expression, span: SourceSpan::new(start, end), id: self.node_id() })
    }

    fn match_compound_assignment(&mut self) -> Option<CompoundAssignmentOp> {
        let operator = match self.peek()?.kind {
            TokenKind::PlusEquals => CompoundAssignmentOp::Add,
            TokenKind::MinusEquals => CompoundAssignmentOp::Subtract,
            TokenKind::StarEquals => CompoundAssignmentOp::Multiply,
            TokenKind::PlusPercentEquals => CompoundAssignmentOp::WrappingAdd,
            TokenKind::MinusPercentEquals => CompoundAssignmentOp::WrappingSubtract,
            TokenKind::StarPercentEquals => CompoundAssignmentOp::WrappingMultiply,
            TokenKind::PlusPipeEquals => CompoundAssignmentOp::SaturatingAdd,
            TokenKind::MinusPipeEquals => CompoundAssignmentOp::SaturatingSubtract,
            TokenKind::StarPipeEquals => CompoundAssignmentOp::SaturatingMultiply,
            TokenKind::SlashEquals => CompoundAssignmentOp::Divide,
            TokenKind::PercentEquals => CompoundAssignmentOp::Remainder,
            TokenKind::AmpersandEquals => CompoundAssignmentOp::BitwiseAnd,
            TokenKind::PipeEquals => CompoundAssignmentOp::BitwiseOr,
            TokenKind::CaretEquals => CompoundAssignmentOp::BitwiseXor,
            TokenKind::ShiftLeftEquals => CompoundAssignmentOp::ShiftLeft,
            TokenKind::ShiftRightEquals => CompoundAssignmentOp::ShiftRight,
            _ => return None,
        };
        self.advance_required("compound assignment operator").ok()?;
        Some(operator)
    }

    fn parse_compound_assignment(
        &mut self,
        expression: Expr,
        operator: CompoundAssignmentOp,
    ) -> Result<Stmt, ParseError> {
        let value = self.parse_expression()?;
        let end = self.expect_simple(TokenKind::Semicolon, "`;`")?.span.end;
        let span = SourceSpan::new(expression_span(&expression).start, end);
        let target = self.parse_place(expression, span)?;
        Ok(Stmt::CompoundAssignment { target, operator, value, span, id: self.node_id() })
    }

    fn parse_assignment(&mut self, expression: Expr) -> Result<Stmt, ParseError> {
        let value = self.parse_expression()?;
        let end = self.expect_simple(TokenKind::Semicolon, "`;`")?.span.end;
        let span = SourceSpan::new(expression_span(&expression).start, end);
        let target = self.parse_place(expression, span)?;
        Ok(Stmt::Assignment { target, value, span, id: self.node_id() })
    }

    fn parse_place(&mut self, expression: Expr, span: SourceSpan) -> Result<Place, ParseError> {
        match expression {
            Expr::Identifier { name, span, .. } => {
                Ok(Place::Binding { name, span, id: self.node_id() })
            }
            Expr::FieldAccess { object, field, span, .. } => Ok(Place::Field {
                object: Box::new(self.parse_place(*object, span)?),
                field,
                span,
                id: self.node_id(),
            }),
            Expr::Index { target, index, span, .. } => Ok(Place::Index {
                target: Box::new(self.parse_place(*target, span)?),
                index,
                span,
                id: self.node_id(),
            }),
            _ => Err(ParseError {
                code: ParseErrorCode::UnexpectedToken,
                kind: ParseErrorKind::UnexpectedToken {
                    expected: "assignable binding, field, or index".to_owned(),
                    found: self.peek().map(|token| token.kind.clone()).unwrap_or(TokenKind::Eof),
                },
                span,
            }),
        }
    }

    /// Parses `return <expression>;`. REQ-OWN-0108: a `return` names the value that it hands to
    /// the caller, so one without a value is `E1028` (BUG-0283). REQ-OWN-0107: a verb that
    /// returns nothing has no `return`, so every `return` in it is `E1172`, reported at the
    /// keyword before what follows it is read (BUG-0284, BUG-0286).
    fn parse_return_statement(&mut self) -> Result<Stmt, ParseError> {
        let keyword = self.previous().span;
        if !self.verb_returns_value {
            return Err(ParseError {
                code: ParseErrorCode::ReturnWithoutResult,
                kind: ParseErrorKind::Return(ReturnSyntaxFault::ReturnWithoutResult),
                span: keyword,
            });
        }
        if let Some(semicolon) = self.peek().filter(|token| token.kind == TokenKind::Semicolon) {
            return Err(ParseError {
                code: ParseErrorCode::ReturnWithoutValue,
                kind: ParseErrorKind::Return(ReturnSyntaxFault::ReturnWithoutValue),
                span: SourceSpan::new(keyword.start, semicolon.span.end),
            });
        }
        let value = self.parse_expression()?;
        let end = self.expect_simple(TokenKind::Semicolon, "`;`")?.span.end;
        Ok(Stmt::Return { value, span: SourceSpan::new(keyword.start, end), id: self.node_id() })
    }

    fn parse_loop_control_statement(&mut self, is_break: bool) -> Result<Stmt, ParseError> {
        let start = self.previous().span.start;
        let end = self.expect_simple(TokenKind::Semicolon, "`;`")?.span.end;
        let span = SourceSpan::new(start, end);
        Ok(if is_break {
            Stmt::Break { span, id: self.node_id() }
        } else {
            Stmt::Continue { span, id: self.node_id() }
        })
    }

    /// `drop(name);` releases the binding `name` (REQ-CLEAN-0034). `drop(value);` is the
    /// explicit discard of a fresh value, a call result, a constructor, a struct literal or a buffer
    /// literal (REQ-TYPE-0020): it is kept as an expression statement that calls the `drop`
    /// intrinsic on the value, which the analyzer and the code generator recognise
    /// by `crate::ast::explicit_discard_operand`. Any other operand is read as a binding name, so
    /// its errors are the ones of a binding.
    fn parse_drop_statement(&mut self) -> Result<Stmt, ParseError> {
        let start = self.previous().span.start;
        self.expect_simple(TokenKind::LeftParen, "`(`")?;
        if !(self.check_identifier() && self.peek_next_is(&TokenKind::RightParen))
            && let Some(statement) = self.try_parse_drop_call(start)?
        {
            return Ok(statement);
        }
        let name = identifier_text(&self.take_identifier("binding name")?.kind);
        self.expect_simple(TokenKind::RightParen, "`)`")?;
        let end = self.expect_simple(TokenKind::Semicolon, "`;`")?.span.end;
        Ok(Stmt::Drop { name, span: SourceSpan::new(start, end), id: self.node_id() })
    }

    /// The statement `drop(value);` after its `(`, or `None` (with the cursor put back) when the
    /// operand is not a fresh value.
    fn try_parse_drop_call(&mut self, start: usize) -> Result<Option<Stmt>, ParseError> {
        let saved = self.cursor;
        let operand = match self.parse_expression() {
            Ok(
                operand @ (Expr::Call { .. }
                | Expr::DottedCall { .. }
                | Expr::StructLit { .. }
                | Expr::BufferLiteral { .. }),
            ) => operand,
            _ => {
                self.cursor = saved;
                return Ok(None);
            }
        };
        let close = self.expect_simple(TokenKind::RightParen, "`)`")?.span.end;
        let end = self.expect_simple(TokenKind::Semicolon, "`;`")?.span.end;
        let argument = crate::ast::Argument {
            name: None,
            role: None,
            role_span: None,
            role_resolution: crate::ast::ArgumentRoleResolution::Unspecified,
            expression: operand,
        };
        let call = Expr::Call {
            callee: "drop".to_owned(),
            resolved_type: None,
            generic_arguments: Vec::new(),
            arguments: vec![argument],
            span: SourceSpan::new(start, close),
            id: self.node_id(),
        };
        Ok(Some(Stmt::Expression {
            expression: call,
            span: SourceSpan::new(start, end),
            id: self.node_id(),
        }))
    }

    fn parse_owner_declaration(&mut self) -> Result<Stmt, ParseError> {
        let (role, name, declared_type, start) = self.parse_owner_header()?;
        self.expect_simple(TokenKind::Equals, "`=`")?;
        let initializer = self.parse_owner_initializer(&role, start)?;
        let end = self.expect_simple(TokenKind::Semicolon, "`;`")?.span.end;
        // The spelling is what later passes rewrite; the unresolved type only
        // carries the source spans of the type and its arguments, which the
        // module annotation copies onto the resolved type.
        Ok(Stmt::OwnerDecl {
            origin: crate::ast::BindingOrigin::Written,
            role,
            name,
            ty: declared_type.as_ref().map(crate::ast::TypeName::spelling),
            resolved_type: declared_type,
            initializer,
            span: SourceSpan::new(start, end),
            id: self.node_id(),
        })
    }

    fn parse_owner_header(
        &mut self,
    ) -> Result<(Role, String, Option<crate::ast::TypeName>, usize), ParseError> {
        let role_token = self.advance_required("binding role")?;
        let role = match role_token.kind {
            TokenKind::Erg => Role::Erg,
            TokenKind::Abs => Role::Abs,
            TokenKind::Ins => Role::Ins,
            found => {
                return Err(ParseError {
                    code: ParseErrorCode::UnexpectedToken,
                    kind: ParseErrorKind::UnexpectedToken {
                        expected: "`erg`, `abs`, or `ins`".to_owned(),
                        found,
                    },
                    span: role_token.span,
                });
            }
        };
        let name_token = self.take_identifier("binding name")?;
        let name = identifier_text(&name_token.kind);
        let ty =
            if self.match_simple(TokenKind::Colon) { Some(self.parse_type_name()?) } else { None };
        Ok((role, name, ty, role_token.span.start))
    }

    fn parse_owner_initializer(&mut self, role: &Role, start: usize) -> Result<Expr, ParseError> {
        let initializer = if *role == Role::Abs {
            self.expect_simple(TokenKind::Ref, "`ref`")?;
            let expression = self.parse_expression()?;
            let span = SourceSpan::new(start, expression_span(&expression).end);
            Expr::Borrow { expression: Box::new(expression), span, id: self.node_id() }
        } else {
            self.parse_expression()?
        };
        Ok(initializer)
    }
}
