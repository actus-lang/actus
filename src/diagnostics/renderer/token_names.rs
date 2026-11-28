use crate::lexer::TokenKind;

/// Names a token the way the user wrote it, for "expected X, found Y"
/// messages: `end of file`, ``identifier `i` ``, ``keyword `for` ``,
/// ``integer literal `10` `` or the quoted punctuation such as `` `{` ``.
pub(super) fn describe_token(kind: &TokenKind) -> String {
    match kind {
        TokenKind::Eof => "end of file".to_owned(),
        TokenKind::Identifier(name) => format!("identifier `{name}`"),
        TokenKind::Integer { value, suffix } => {
            format!("integer literal `{value}{}`", suffix.as_deref().unwrap_or(""))
        }
        TokenKind::FloatLiteral { value, suffix } => {
            format!("float literal `{value}{}`", suffix.as_deref().unwrap_or(""))
        }
        TokenKind::StringLiteral(_) => "string literal".to_owned(),
        TokenKind::DocString(_) => "documentation block".to_owned(),
        TokenKind::IntType { signed, width } => {
            format!("type `{}{width}`", if *signed { 'i' } else { 'u' })
        }
        TokenKind::FloatType { width } => format!("type `f{width}`"),
        TokenKind::VoidType => "type `Void`".to_owned(),
        other => match keyword_spelling(other) {
            Some(keyword) => format!("keyword `{keyword}`"),
            None => format!("`{}`", symbol_spelling(other)),
        },
    }
}

/// The source spelling of a keyword token, or `None` for any other token.
fn keyword_spelling(kind: &TokenKind) -> Option<&'static str> {
    Some(match kind {
        TokenKind::Verb => "verb",
        TokenKind::Extern => "extern",
        TokenKind::Unsafe => "unsafe",
        TokenKind::Erg => "erg",
        TokenKind::Abs => "abs",
        TokenKind::Dat => "dat",
        TokenKind::Ins => "ins",
        TokenKind::Ref => "ref",
        TokenKind::Drop => "drop",
        TokenKind::Return => "return",
        TokenKind::Loop => "loop",
        TokenKind::Break => "break",
        TokenKind::Continue => "continue",
        TokenKind::Struct => "struct",
        TokenKind::Pack => "pack",
        TokenKind::Serialize => "serialize",
        TokenKind::Enum => "enum",
        TokenKind::Role => "role",
        TokenKind::Perform => "perform",
        TokenKind::Const => "const",
        TokenKind::Dynamic => "dynamic",
        TokenKind::Meta => "meta",
        TokenKind::Open => "open",
        TokenKind::Import => "import",
        TokenKind::For => "for",
        TokenKind::Repeat => "repeat",
        TokenKind::In => "in",
        TokenKind::Case => "case",
        TokenKind::As => "as",
        TokenKind::If => "if",
        TokenKind::Else => "else",
        TokenKind::True => "true",
        TokenKind::False => "false",
        _ => return None,
    })
}

/// The source spelling of a punctuation or operator token.
fn symbol_spelling(kind: &TokenKind) -> &'static str {
    match kind {
        TokenKind::LeftBrace => "{",
        TokenKind::RightBrace => "}",
        TokenKind::LeftParen => "(",
        TokenKind::RightParen => ")",
        TokenKind::LeftBracket => "[",
        TokenKind::RightBracket => "]",
        TokenKind::Colon => ":",
        TokenKind::ColonColon => "::",
        TokenKind::Comma => ",",
        TokenKind::Semicolon => ";",
        TokenKind::Dot => ".",
        TokenKind::DotDot => "..",
        TokenKind::Question => "?",
        TokenKind::Arrow => "->",
        TokenKind::FatArrow => "=>",
        TokenKind::Underscore => "_",
        other => operator_spelling(other),
    }
}

/// The source spelling of an arithmetic, comparison, bitwise or assignment operator.
fn operator_spelling(kind: &TokenKind) -> &'static str {
    match kind {
        TokenKind::Equals => "=",
        TokenKind::PlusEquals => "+=",
        TokenKind::MinusEquals => "-=",
        TokenKind::StarEquals => "*=",
        TokenKind::PlusPercentEquals => "+%=",
        TokenKind::MinusPercentEquals => "-%=",
        TokenKind::StarPercentEquals => "*%=",
        TokenKind::PlusPipeEquals => "+|=",
        TokenKind::MinusPipeEquals => "-|=",
        TokenKind::StarPipeEquals => "*|=",
        TokenKind::SlashEquals => "/=",
        TokenKind::PercentEquals => "%=",
        TokenKind::AmpersandEquals => "&=",
        TokenKind::PipeEquals => "|=",
        TokenKind::CaretEquals => "^=",
        TokenKind::ShiftLeftEquals => "<<=",
        TokenKind::ShiftRightEquals => ">>=",
        TokenKind::LessThan => "<",
        TokenKind::LessEquals => "<=",
        TokenKind::GreaterThan => ">",
        TokenKind::GreaterEquals => ">=",
        TokenKind::DoubleEquals => "==",
        TokenKind::BangEquals => "!=",
        TokenKind::Bang => "!",
        TokenKind::Percent => "%",
        TokenKind::AndAnd => "&&",
        TokenKind::OrOr => "||",
        TokenKind::Ampersand => "&",
        TokenKind::Pipe => "|",
        TokenKind::Caret => "^",
        TokenKind::Tilde => "~",
        TokenKind::ShiftLeft => "<<",
        TokenKind::ShiftRight => ">>",
        TokenKind::Plus => "+",
        TokenKind::Minus => "-",
        TokenKind::Star => "*",
        TokenKind::PlusPercent => "+%",
        TokenKind::MinusPercent => "-%",
        TokenKind::StarPercent => "*%",
        TokenKind::PlusPipe => "+|",
        TokenKind::MinusPipe => "-|",
        TokenKind::StarPipe => "*|",
        TokenKind::Slash => "/",
        _ => "?",
    }
}
