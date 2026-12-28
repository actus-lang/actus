use crate::ast::{GenericParamKind, Program, TopLevelDecl};
use crate::lexer::{SourceSpan, Token};
use crate::parser::parse;
use crate::project::check::OpenSources;
use crate::semantic::{AccessState, OwnershipState};
use crate::target::TargetSpec;

use super::super::definition::{ParsedText, calls_performer, method_declared_at, possible_methods};
use super::super::uri::file_uri_to_path;
use super::formatting::{
    block_info, declaration_documentation, declaration_signature, format_markdown, pack_field_info,
    parameter_info, role_name, type_name,
};
use super::identity;
use super::imports::imported_infos;
use super::model::SymbolInfo;
use super::tokens::{identifier_at, operator_at, qualifier_before, range};
use crate::lsp::editor::package::PackageAnalysis;
use crate::lsp::workspace::position::{LineIndex, LspPosition};

/// `analysis` is the analysis of the current text of the document when its package
/// checks: it names the declaration of a type or a verb by identity.
pub(in crate::lsp) fn find_hover(
    uri: &str,
    source: &str,
    position: &LspPosition,
    overlays: &OpenSources,
    target: &TargetSpec,
    analysis: Option<&PackageAnalysis>,
) -> Option<super::HoverInfo> {
    let tokens = crate::lexer::scan(source).0;
    let offset = LineIndex::new(source).byte_offset(source, position)?;
    if let Some((operator, span)) = operator_at(&tokens, offset) {
        return Some(super::HoverInfo {
            contents: operator_documentation(operator).to_owned(),
            range: range(source, span),
        });
    }
    if let Some(hover) = boolean_literal_hover(source, &tokens, offset) {
        return Some(hover);
    }
    let (name, name_span) = identifier_at(&tokens, offset)?;
    let program = target_program(&tokens, target)?;
    let named = Named {
        uri,
        source,
        tokens: &tokens,
        program: &program,
        name: &name,
        span: name_span,
        offset,
    };
    leading_hover(&named).or_else(|| declaration_hover(&named, overlays, target, analysis))
}

/// The name under the cursor, with the text and the program it is in.
struct Named<'a> {
    uri: &'a str,
    source: &'a str,
    tokens: &'a [Token],
    program: &'a Program,
    name: &'a str,
    span: SourceSpan,
    offset: usize,
}

/// A primitive type, an arena place, an argument role or a binding.
fn leading_hover(named: &Named<'_>) -> Option<super::HoverInfo> {
    let Named { source, tokens, program, name, span, offset, .. } = *named;
    let hover = |contents: String| super::HoverInfo { contents, range: range(source, span) };
    if crate::ast::primitive_type(name).is_some() {
        return Some(hover(format!("```actus\ntype {name}\n```")));
    }
    if name == "place"
        && let Some(info) = arena_place_info(source, program, tokens, span, offset)
    {
        return Some(hover(format_markdown(&info, source, info.span.start)));
    }
    if let Some(info) = semantic_argument_role_info(program, offset) {
        return Some(super::HoverInfo { contents: info.0, range: range(source, info.1) });
    }
    let info = semantic_binding_info(source, program, name, offset)?;
    Some(hover(format_markdown(&info, source, info.span.start)))
}

/// A declaration: by identity when the package checks, else by name in the file and
/// in the imports (several offers are listed, a name written after a module is that
/// module's, REQ-DIAG-0019).
fn declaration_hover(
    named: &Named<'_>,
    overlays: &OpenSources,
    target: &TargetSpec,
    analysis: Option<&PackageAnalysis>,
) -> Option<super::HoverInfo> {
    let Named { uri, source, tokens, program, name, span, offset } = *named;
    let hover = |contents: String| super::HoverInfo { contents, range: range(source, span) };
    if let Some(analysis) = analysis
        && let Some(path) = file_uri_to_path(uri)
        && let Some(contents) = identity::qualified_hover(analysis, &path, offset)
    {
        return Some(hover(contents));
    }
    let path = file_uri_to_path(uri)?;
    let text = ParsedText { path: &path, uri, source, program };
    if let Some(method) = method_declared_at(&text, offset) {
        return Some(hover(identity::method_hover(&method)));
    }
    let declared = module_declaration_hover(named, overlays, target);
    let is_recorded = analysis
        .and_then(PackageAnalysis::declarations)
        .is_some_and(|index| index.use_at(&path, offset).is_some());
    let can_be_method = qualifier_before(tokens, span).is_none() && calls_performer(tokens, offset);
    if is_recorded || !can_be_method {
        return declared.map(hover);
    }
    let methods = possible_methods(&text, name, overlays, analysis);
    if methods.is_empty() {
        return declared.map(hover);
    }
    Some(hover(identity::possible_callees_hover(name, declared, &methods)))
}

/// The declaration of a module that the name has: of the file, of the language or of a module that
/// the file imports.
fn module_declaration_hover(
    named: &Named<'_>,
    overlays: &OpenSources,
    target: &TargetSpec,
) -> Option<String> {
    let Named { uri, source, tokens, program, name, span, offset } = *named;
    let namespace = qualifier_before(tokens, span);
    // A name written after a module is that module's declaration, never a
    // declaration of the file that has the same name. A declaration of the
    // file is what its name means there, also when the language has the name.
    let after_module = namespace
        .as_deref()
        .is_some_and(|namespace| super::super::definition::is_import_binding(program, namespace));
    let local = || (!after_module).then(|| local_info(source, program, name, offset)).flatten();
    let mut info = match local().or_else(|| intrinsic_info(name)) {
        Some(info) => info,
        None => {
            let mut offers =
                imported_infos(uri, program, namespace.as_deref(), name, overlays, target);
            if offers.len() > 1 {
                return Some(identity::candidates_hover(name, &offers));
            }
            offers.pop()?.1
        }
    };
    append_target_details(&mut info, target);
    Some(format_markdown(&info, source, span.start))
}

fn boolean_literal_hover(
    source: &str,
    tokens: &[Token],
    offset: usize,
) -> Option<super::HoverInfo> {
    let token = tokens.iter().find(|token| {
        token.span.start <= offset
            && offset <= token.span.end
            && matches!(token.kind, crate::lexer::TokenKind::True | crate::lexer::TokenKind::False)
    })?;
    Some(super::HoverInfo {
        contents: "```actus\ntype Bool\n```".to_owned(),
        range: range(source, token.span),
    })
}

fn target_program(tokens: &[Token], target: &TargetSpec) -> Option<Program> {
    crate::semantic::filter_program_for_target_checked(&parse(tokens.to_vec()).ok()?, target).ok()
}

fn semantic_argument_role_info(program: &Program, offset: usize) -> Option<(String, SourceSpan)> {
    let model = crate::semantic::analyze(program).ok()?;
    let fact = model
        .argument_roles
        .iter()
        .find(|fact| fact.argument_span.start <= offset && offset <= fact.argument_span.end)?;
    let source_name = match fact.source {
        crate::semantic::ArgumentRoleSource::Explicit => "explicit",
        crate::semantic::ArgumentRoleSource::Inferred => "inferred",
    };
    let role = match fact.role {
        crate::ast::Role::Abs => "abs",
        crate::ast::Role::Ins => "ins",
        crate::ast::Role::Erg => "erg",
        crate::ast::Role::Dat => "dat",
    };
    Some((
        format!(
            "```actus\nargument role: {role} ({source_name})\n```\n\nParameter `{}` of `{}`.",
            fact.parameter, fact.callee
        ),
        fact.argument_span,
    ))
}

fn append_target_details(info: &mut SymbolInfo, target: &TargetSpec) {
    if info.signature.starts_with("pack ") {
        let details = format!(
            "Target data model: `{}`; pointer width `{:?}`; endianness `{:?}`; entry contract `{}`.",
            target.triple(),
            target.pointer_width,
            target.endianness,
            match target.entry_contract() {
                crate::target::EntryContract::Hosted => "hosted",
                crate::target::EntryContract::Freestanding => "freestanding",
            },
        );
        info.documentation = Some(match info.documentation.take() {
            Some(documentation) => format!("{documentation}\n\n{details}"),
            None => details,
        });
    }
}

fn semantic_binding_info(
    source: &str,
    program: &Program,
    name: &str,
    offset: usize,
) -> Option<SymbolInfo> {
    let model = crate::semantic::analyze(program).ok()?;
    let (index, binding) = model
        .bindings
        .iter()
        .enumerate()
        .filter(|(_, binding)| binding.name == name && binding.span.start <= offset)
        .max_by_key(|(_, binding)| binding.span.start)?;
    let bound = model.binding_type_names.get(&index)?;
    let type_name = format_type_name(bound);
    let identifier =
        super::tokens::identifier_span(source, binding.span, name).unwrap_or(binding.span);
    let documentation = box_documentation(bound).or_else(|| indexed_type_documentation(&type_name));
    Some(SymbolInfo {
        signature: format!(
            "{} {name}: {type_name} [ownership: {}; access: {}]",
            role_name(&binding.role),
            ownership_name(&binding.ownership),
            access_name(&binding.access),
        ),
        span: identifier,
        documentation,
    })
}

/// What a binding of the standard owner `Boxed[T]` holds (REQ-STD-0020).
fn box_documentation(type_name: &crate::ast::TypeName) -> Option<String> {
    let contents = format_type_name(type_name.boxed_contents()?);
    Some(format!(
        "Compiler facts: owns a block that holds one `{contents}`; its fields and elements are those of `{contents}`; the block is freed when the owner ends."
    ))
}

fn indexed_type_documentation(type_name: &str) -> Option<String> {
    if type_name == "Buffer" {
        return Some(
            "Compiler facts: element type `u8`; valid dynamic indexes satisfy `0 <= index < length`; out-of-bounds access uses the deterministic runtime trap.".to_owned(),
        );
    }
    let arguments =
        type_name.strip_prefix("Array[")?.strip_suffix(']')?.split(", ").collect::<Vec<_>>();
    (arguments.len() == 2).then(|| format!(
        "Compiler facts: element type `{}`; capacity `{}`; valid dynamic indexes satisfy `0 <= index < {}`; out-of-bounds access uses the deterministic runtime trap.",
        arguments[0], arguments[1], arguments[1]
    ))
}

fn format_type_name(type_name: &crate::ast::TypeName) -> String {
    if type_name.arguments.is_empty() {
        return type_name.name.clone();
    }
    format!(
        "{}[{}]",
        type_name.name,
        type_name.arguments.iter().map(format_type_name).collect::<Vec<_>>().join(", ")
    )
}

fn ownership_name(state: &OwnershipState) -> String {
    match state {
        OwnershipState::Active => "Active".to_owned(),
        OwnershipState::PartiallyMoved { fields } => {
            format!("PartiallyMoved({})", fields.join(", "))
        }
        OwnershipState::Moved => "Moved".to_owned(),
        OwnershipState::Dropped => "Dropped".to_owned(),
    }
}

fn access_name(state: &AccessState) -> String {
    match state {
        AccessState::Mutable => "Mutable".to_owned(),
        AccessState::Frozen { borrow_ids } => format!("Frozen({})", borrow_ids.len()),
        AccessState::Suspended { loan_id } => format!("Suspended({loan_id})"),
    }
}

fn operator_documentation(operator: &str) -> &'static str {
    match operator {
        "&&" | "||" => {
            "```actus\nlogical operator: Bool -> Bool\n```\n\nShort-circuits the right operand."
        }
        "as" => {
            "```actus\nchecked integer cast: expr as Type\n```\n\nRejects constant overflow and traps on dynamic overflow."
        }
        "==" | "!=" => {
            "```actus\nequality operator -> Bool\n```\n\nRequires compatible operand families without implicit conversion."
        }
        "%" => {
            "```actus\ninteger remainder\n```\n\nZero divisors are rejected when statically provable or trapped at runtime."
        }
        "<<" | ">>" => {
            "```actus\ninteger shift\n```\n\nThe count must be unsigned and smaller than the destination width."
        }
        "<" | "<=" | ">" | ">=" => {
            "```actus\nrelational operator -> Bool\n```\n\nSignedness and numeric family must match."
        }
        _ => {
            "```actus\ninteger bitwise operator\n```\n\nPreserves the validated integer family and width."
        }
    }
}

fn intrinsic_info(name: &str) -> Option<SymbolInfo> {
    let (signature, documentation) = match name {
        "print" => (
            "print(string: String | int: Int | byte: u8 | bool: Bool | buffer: Buffer) -> Result[Int, IoError]",
            "Writes one typed value to standard output, exactly its bytes and no newline; formatted integer and boolean forms are also supported.",
        ),
        "println" => (
            "println(string: String | int: Int | byte: u8 | bool: Bool | buffer: Buffer) -> Result[Int, IoError]",
            "Writes one typed value and a line ending; formatted integer and boolean forms are also supported.",
        ),
        "Boxed" => (
            "Boxed[T]",
            "The owner of one value of `T` in a block of its own (`std::boxed`). `box(value: dat T { .. })` builds it; `abs` observes the contents, `ins` lends them and `dat` hands over the box. Its release ends the contents and frees the block.",
        ),
        "copy" => (
            "copy(abs value: scalar) -> scalar",
            "Explicitly reuses an integer or boolean scalar or a `meta copy` struct, enum or pack without consuming the caller.",
        ),
        _ => return None,
    };
    Some(SymbolInfo {
        signature: signature.to_owned(),
        span: SourceSpan::new(0, 0),
        documentation: Some(documentation.to_owned()),
    })
}

fn arena_place_info(
    source: &str,
    program: &Program,
    tokens: &[Token],
    method_span: SourceSpan,
    offset: usize,
) -> Option<SymbolInfo> {
    let method_index = tokens.iter().position(|token| token.span == method_span)?;
    let receiver = tokens.get(method_index.checked_sub(2)?)?;
    if !matches!(tokens.get(method_index.checked_sub(1)?)?.kind, crate::lexer::TokenKind::Dot) {
        return None;
    }
    let crate::lexer::TokenKind::Identifier(receiver_name) = &receiver.kind else { return None };
    let owner = local_info(source, program, receiver_name, offset)?;
    let type_name = owner.signature.split_once(": ")?.1;
    let capacity = type_name.strip_prefix("Arena[")?.strip_suffix(']')?;
    Some(SymbolInfo {
        signature: format!("Arena[{capacity}].place(value) -> ins T"),
        span: method_span,
        documentation: Some(
            "Places a value in the arena using aligned bump-pointer storage.".to_owned(),
        ),
    })
}

fn local_info(source: &str, program: &Program, name: &str, offset: usize) -> Option<SymbolInfo> {
    for declaration in &program.declarations {
        if let Some(info) = generic_parameter_info(source, declaration, name, offset) {
            return Some(info);
        }
        if let Some(info) = declaration_info(source, declaration, name) {
            return Some(info);
        }
        if let TopLevelDecl::Struct(definition) = declaration
            && let Some(info) = struct_field_info(source, definition, name)
        {
            return Some(info);
        }
        if let TopLevelDecl::Pack(pack) = declaration
            && let Some(info) = pack_field_info(source, pack, name)
        {
            return Some(info);
        }
        if let TopLevelDecl::Verb(verb) = declaration
            && verb.span.start <= offset
            && offset <= verb.span.end
        {
            if let Some(info) = parameter_info(source, &verb.params, name) {
                return Some(info);
            }
            if let Some(info) = block_info(source, &verb.body.statements, name) {
                return Some(info);
            }
        }
    }
    None
}

fn struct_field_info(
    source: &str,
    definition: &crate::ast::StructDef,
    name: &str,
) -> Option<SymbolInfo> {
    let field = definition.fields.iter().find(|field| field.name == name)?;
    let role = match field.role {
        crate::ast::StructFieldRole::Value => "value",
        crate::ast::StructFieldRole::Erg => "erg",
        crate::ast::StructFieldRole::Abs => "abs",
        crate::ast::StructFieldRole::Ins => "ins",
    };
    Some(SymbolInfo {
        signature: format!("{role} {}: {}", field.name, type_name(&field.ty)),
        span: super::tokens::identifier_span(source, field.span, name).unwrap_or(field.span),
        documentation: field.doc.clone(),
    })
}

fn generic_parameter_info(
    source: &str,
    declaration: &TopLevelDecl,
    name: &str,
    offset: usize,
) -> Option<SymbolInfo> {
    let (parameters, declaration_span) = match declaration {
        TopLevelDecl::Verb(value) => (&value.generic_parameters, value.span),
        TopLevelDecl::ExternalVerb(value) => (&value.generic_parameters, value.span),
        TopLevelDecl::Struct(value) => (&value.generic_parameters, value.span),
        TopLevelDecl::Enum(value) => (&value.generic_parameters, value.span),
        _ => return None,
    };
    if !(declaration_span.start <= offset && offset <= declaration_span.end) {
        return None;
    }
    let parameter = parameters.iter().find(|parameter| parameter.name == name)?;
    let signature = match &parameter.kind {
        GenericParamKind::Type => format!("type {name}"),
        GenericParamKind::Const { domain } => format!("const {name}: {}", type_name(domain)),
    };
    Some(SymbolInfo {
        signature,
        span: super::tokens::identifier_span(source, parameter.span, name)
            .unwrap_or(parameter.span),
        documentation: Some("Generic parameter declared by this declaration.".to_owned()),
    })
}

pub(super) fn declaration_info(
    source: &str,
    declaration: &TopLevelDecl,
    name: &str,
) -> Option<SymbolInfo> {
    if declaration_name(declaration) != Some(name) {
        return None;
    }
    let span = match declaration {
        TopLevelDecl::Verb(value) => value.span,
        TopLevelDecl::ExternalVerb(value) => value.span,
        TopLevelDecl::Struct(value) => value.span,
        TopLevelDecl::Enum(value) => value.span,
        TopLevelDecl::Role(value) => value.span,
        TopLevelDecl::Pack(value) => value.span,
        _ => return None,
    };
    Some(SymbolInfo {
        signature: declaration_signature(declaration)?,
        span: super::tokens::identifier_span(source, span, name).unwrap_or(span),
        documentation: declaration_documentation(declaration),
    })
}

pub(super) fn declaration_name(declaration: &TopLevelDecl) -> Option<&str> {
    match declaration {
        TopLevelDecl::Verb(value) => Some(&value.name),
        TopLevelDecl::ExternalVerb(value) => Some(&value.name),
        TopLevelDecl::Struct(value) => Some(&value.name),
        TopLevelDecl::Enum(value) => Some(&value.name),
        TopLevelDecl::Role(value) => Some(&value.name),
        TopLevelDecl::Pack(value) => Some(&value.name),
        _ => None,
    }
}
