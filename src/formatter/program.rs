use crate::ast::{Program, Role, TopLevelDecl};
use crate::lexer::SourceSpan;

use super::SourceComment;
use super::doc_wrap::wrap_documentation;

pub fn format_program(program: &Program) -> String {
    format_program_with_comments(program, &[])
}

/// Formats `program` without its source text. A string literal is written in
/// its canonical spelling, because the spelling it had is not known.
pub fn format_program_with_comments(program: &Program, comments: &[SourceComment]) -> String {
    format_program_with_source(program, "", comments)
}

/// Formats `program`, which was parsed from `source`, and writes every string
/// literal back exactly as it is written in `source`, escapes included
/// (REQ-LEX-0007). The spelling is read through the literal's span; the decoded
/// value of the literal is only the fallback for a span that does not name the
/// literal.
pub fn format_program_with_source(
    program: &Program,
    source: &str,
    comments: &[SourceComment],
) -> String {
    let mut formatter = Formatter {
        output: String::new(),
        indent: 0,
        source,
        meta_spellings: super::meta_spellings::MetaSpellings::from_source(source),
        comments,
        next_comment: 0,
        render_ast_docs: comments.is_empty(),
    };
    formatter.program(program);
    formatter.emit_remaining_comments();
    if !formatter.output.is_empty() && !formatter.output.ends_with('\n') {
        formatter.output.push('\n');
    }
    formatter.output
}

/// The canonical target line width (docs/language/style-and-conventions.md).
pub(super) const LINE_WIDTH: usize = 100;

pub(super) struct Formatter<'comments> {
    pub(in crate::formatter) output: String,
    pub(in crate::formatter) indent: usize,
    pub(in crate::formatter) source: &'comments str,
    pub(in crate::formatter) meta_spellings: super::meta_spellings::MetaSpellings,
    pub(in crate::formatter) comments: &'comments [SourceComment],
    pub(in crate::formatter) next_comment: usize,
    pub(in crate::formatter) render_ast_docs: bool,
}

impl Formatter<'_> {
    fn program(&mut self, program: &Program) {
        for scope in &program.file_metadata {
            if matches!(scope, crate::ast::LimitlessScope::File) {
                self.output.push_str("meta limitless(\"file\")\n");
            }
        }
        let imports = program
            .declarations
            .iter()
            .filter(|declaration| matches!(declaration, TopLevelDecl::Import(_)))
            .cloned()
            .collect::<Vec<_>>();
        let mut imports_emitted = false;
        let mut index = 0;
        while index < program.declarations.len() {
            let declaration = &program.declarations[index];
            if matches!(declaration, TopLevelDecl::Import(_)) && imports_emitted {
                index += 1;
                continue;
            }
            let adjacent_constants = index > 0
                && matches!(program.declarations[index - 1], TopLevelDecl::Constant(_))
                && matches!(declaration, TopLevelDecl::Constant(_));
            if (index > 0 && !adjacent_constants) || !program.file_metadata.is_empty() {
                if self.output.ends_with('\n') {
                    self.output.push('\n');
                } else {
                    self.output.push_str("\n\n");
                }
            }
            if self.render_ast_docs && declaration_doc(declaration).is_some() {
                self.skip_comments_before(declaration_span(declaration).start);
            } else {
                self.emit_comments_before(declaration_span(declaration).start);
            }
            if matches!(declaration, TopLevelDecl::Import(_)) {
                if !imports_emitted {
                    let requires_block = imports.len() > 1
                        || imports.iter().any(|declaration| {
                            matches!(declaration, TopLevelDecl::Import(import) if import.is_open)
                        });
                    if requires_block {
                        self.import_group(&imports);
                    } else {
                        self.top_level(declaration);
                    }
                    imports_emitted = true;
                }
                index += 1;
            } else {
                self.top_level(declaration);
                index += 1;
            }
            let next = program.declarations.get(index);
            self.emit_trailing_comments(
                next.map_or(usize::MAX, |next| declaration_span(next).start),
            );
        }
    }

    fn top_level(&mut self, declaration: &TopLevelDecl) {
        match declaration {
            TopLevelDecl::Constant(constant) => self.constant(constant),
            TopLevelDecl::Verb(verb) => self.verb(verb),
            TopLevelDecl::ExternalVerb(verb) => self.external_verb(verb),
            TopLevelDecl::Struct(definition) => self.struct_definition(definition),
            TopLevelDecl::Pack(definition) => self.pack_definition(definition),
            TopLevelDecl::Serialize(definition) => self.serialize_definition(definition),
            TopLevelDecl::Enum(definition) => self.enum_definition(definition),
            TopLevelDecl::Role(role) => self.role_definition(role),
            TopLevelDecl::Perform(perform) => self.perform_definition(perform),
            TopLevelDecl::OpenSibling(sibling) => self.open_sibling(sibling),
            TopLevelDecl::Import(import) => self.import(import),
        }
    }

    fn constant(&mut self, constant: &crate::ast::ConstantDecl) {
        self.documentation(constant.doc.as_deref());
        self.line_indent();
        if constant.is_open {
            self.output.push_str("open ");
        }
        self.output.push_str("const ");
        self.output.push_str(&constant.name);
        self.output.push_str(": ");
        self.type_name(&constant.ty);
        self.output.push_str(" = ");
        self.wrapped_expression(&constant.initializer, 1);
        self.output.push_str(";\n");
    }

    /// Width of the line that contains byte offset `start` of the output.
    pub(super) fn width_of_line_at(&self, start: usize) -> usize {
        let line_start = self.output[..start].rfind('\n').map_or(0, |newline| newline + 1);
        let line_end =
            self.output[start..].find('\n').map_or(self.output.len(), |newline| start + newline);
        self.output[line_start..line_end].chars().count()
    }

    pub(super) fn line_indent(&mut self) {
        self.output.push_str(&"    ".repeat(self.indent));
    }

    pub(super) fn documentation(&mut self, doc: Option<&str>) {
        if !self.render_ast_docs {
            return;
        }
        let Some(doc) = doc else { return };
        let lines = doc.lines().collect::<Vec<_>>();
        let indent = "    ".repeat(self.indent);
        let mut text = String::from("\"\"\"");
        if lines.len() == 1 {
            text.push_str(lines[0]);
        } else {
            text.push('\n');
            for line in lines {
                text.push_str(&indent);
                text.push_str(line);
                text.push('\n');
            }
            text.push_str(&indent);
        }
        text.push_str("\"\"\"");
        self.output.push_str(&indent);
        self.output.push_str(&wrap_documentation(&text, &indent));
        self.output.push('\n');
    }

    pub(super) fn type_name(&mut self, type_name: &crate::ast::TypeName) {
        if let Some(role) = &type_name.reference_role {
            self.output.push_str(role_name(role));
            self.output.push(' ');
        }
        self.output.push_str(&type_name.name);
        if !type_name.arguments.is_empty() {
            self.output.push('[');
            for (index, argument) in type_name.arguments.iter().enumerate() {
                if index > 0 {
                    self.output.push_str(", ");
                }
                self.type_name(argument);
            }
            self.output.push(']');
        }
    }

    pub(super) fn generic_parameters(&mut self, parameters: &[crate::ast::GenericParam]) {
        if parameters.is_empty() {
            return;
        }
        self.output.push('[');
        for (index, parameter) in parameters.iter().enumerate() {
            if index > 0 {
                self.output.push_str(", ");
            }
            self.output.push_str(&parameter.name);
            if !parameter.bounds.is_empty() {
                self.output.push_str(": ");
                for (bound_index, bound) in parameter.bounds.iter().enumerate() {
                    if bound_index > 0 {
                        self.output.push_str(" + ");
                    }
                    self.type_name(bound);
                }
            }
        }
        self.output.push(']');
    }

    pub(super) fn emit_comments_before(&mut self, source_start: usize) {
        let mut previous_text: Option<String> = None;
        while self.next_comment < self.comments.len()
            && self.comments[self.next_comment].span.start < source_start
        {
            let text = self.comments[self.next_comment].text.clone();
            self.next_comment += 1;
            // Adjacent identical documentation strings collapse into one;
            // `#` comments are kept as written.
            if text.starts_with("\"\"\"") && previous_text.as_deref() == Some(text.as_str()) {
                continue;
            }
            previous_text = Some(text.clone());
            // A docstring that opens the file is the module's documentation: a different
            // docstring written right after it, with nothing between them, belongs to the next
            // item, so one blank line separates them.
            let follows_module_docs = self.next_comment == 2
                && text.starts_with("\"\"\"")
                && self.comments[0].text.starts_with("\"\"\"")
                && self.output.trim().starts_with("\"\"\"")
                && self.output.trim().ends_with("\"\"\"")
                && self.output.trim().matches("\"\"\"").count() == 2;
            if follows_module_docs && !self.output.ends_with("\n\n") {
                self.output.push('\n');
            }
            if !self.output.is_empty() && !self.output.ends_with('\n') {
                self.output.push('\n');
            }
            let indent = "    ".repeat(self.indent);
            self.output.push_str(&indent);
            self.output.push_str(&wrap_documentation(text.trim_end_matches('\r'), &indent));
            self.output.push('\n');
        }
    }

    /// Keeps `#` comments that followed code on its line at the end of the
    /// line just written, up to the next item at `limit`.
    pub(super) fn emit_trailing_comments(&mut self, limit: usize) {
        while let Some(comment) = self.comments.get(self.next_comment) {
            if !comment.trailing || comment.span.start >= limit {
                return;
            }
            self.output.push(' ');
            self.output.push_str(&comment.text);
            self.next_comment += 1;
        }
    }

    pub(super) fn skip_comments_before(&mut self, source_start: usize) {
        while self.next_comment < self.comments.len()
            && self.comments[self.next_comment].span.start < source_start
        {
            self.next_comment += 1;
        }
    }

    fn emit_remaining_comments(&mut self) {
        let mut previous_text: Option<String> = None;
        while self.next_comment < self.comments.len() {
            let text = self.comments[self.next_comment].text.clone();
            self.next_comment += 1;
            // Adjacent identical documentation strings collapse into one;
            // `#` comments are kept as written.
            if text.starts_with("\"\"\"") && previous_text.as_deref() == Some(text.as_str()) {
                continue;
            }
            previous_text = Some(text.clone());
            if !self.output.is_empty() && !self.output.ends_with('\n') {
                self.output.push('\n');
            }
            let indent = "    ".repeat(self.indent);
            self.output.push_str(&indent);
            self.output.push_str(&wrap_documentation(text.trim_end_matches('\r'), &indent));
            self.output.push('\n');
        }
    }
}

fn declaration_span(declaration: &TopLevelDecl) -> SourceSpan {
    match declaration {
        TopLevelDecl::Constant(value) => value.span,
        TopLevelDecl::Verb(value) => value.span,
        TopLevelDecl::ExternalVerb(value) => value.span,
        TopLevelDecl::Struct(value) => value.span,
        TopLevelDecl::Pack(value) => value.span,
        TopLevelDecl::Serialize(value) => value.span,
        TopLevelDecl::Enum(value) => value.span,
        TopLevelDecl::Role(value) => value.span,
        TopLevelDecl::Perform(value) => value.span,
        TopLevelDecl::OpenSibling(value) => value.span,
        TopLevelDecl::Import(value) => value.span,
    }
}

fn declaration_doc(declaration: &TopLevelDecl) -> Option<&str> {
    match declaration {
        TopLevelDecl::Constant(value) => value.doc.as_deref(),
        TopLevelDecl::Verb(value) => value.doc.as_deref(),
        TopLevelDecl::ExternalVerb(value) => value.doc.as_deref(),
        TopLevelDecl::Struct(value) => value.doc.as_deref(),
        TopLevelDecl::Pack(value) => value.doc.as_deref(),
        TopLevelDecl::Serialize(value) => value.doc.as_deref(),
        TopLevelDecl::Enum(value) => value.doc.as_deref(),
        TopLevelDecl::Role(value) => value.doc.as_deref(),
        TopLevelDecl::Perform(value) => value.doc.as_deref(),
        TopLevelDecl::OpenSibling(value) => value.doc.as_deref(),
        TopLevelDecl::Import(_) => None,
    }
}

pub(super) fn meta_name(metadata: &crate::ast::MetaAttribute) -> String {
    match metadata {
        crate::ast::MetaAttribute::Test => "test".to_owned(),
        crate::ast::MetaAttribute::Target(selector) => {
            format!("target(\"{}\")", escape_string(selector))
        }
        crate::ast::MetaAttribute::Fault(fault) => format!("fault(\"{}\")", fault.name()),
        crate::ast::MetaAttribute::Limitless(scope) => {
            let scope = match scope {
                crate::ast::LimitlessScope::Verb => "verb",
                crate::ast::LimitlessScope::File => "file",
            };
            format!("limitless(\"{scope}\")")
        }
        crate::ast::MetaAttribute::MustUse(reason) => {
            format!("must_use(\"{}\")", escape_string(reason))
        }
        crate::ast::MetaAttribute::Effect(effect) => {
            format!("effect(\"{}\")", effect.name())
        }
        crate::ast::MetaAttribute::Deterministic => "deterministic".to_owned(),
        crate::ast::MetaAttribute::Realtime => "realtime".to_owned(),
        crate::ast::MetaAttribute::Bounded(contract) => format_bounded_metadata(contract),
        crate::ast::MetaAttribute::StackLimit(contract) => {
            format!("stack_limit(bytes: {}u32)", contract.bytes)
        }
        crate::ast::MetaAttribute::Capability(capability) => {
            format!("capability(\"{}\")", capability.name())
        }
        crate::ast::MetaAttribute::Repr(repr) => format!("repr({})", repr.name()),
        crate::ast::MetaAttribute::Volatile => "volatile".to_owned(),
        crate::ast::MetaAttribute::ZeroOnDrop => "zero_on_drop".to_owned(),
        crate::ast::MetaAttribute::Copy => "copy".to_owned(),
        crate::ast::MetaAttribute::Intrinsic(intrinsic) => {
            format!("intrinsic(\"{}\")", intrinsic.name())
        }
    }
}

fn format_bounded_metadata(contract: &crate::ast::BoundedContract) -> String {
    let mut fields = Vec::new();
    if let Some(value) = contract.max_iterations {
        fields.push(format!("max_iterations: {value}u32"));
    }
    if let Some(value) = contract.max_call_depth {
        fields.push(format!("max_call_depth: {value}u32"));
    }
    if let Some(value) = contract.max_calls {
        fields.push(format!("max_calls: {value}u32"));
    }
    if let Some(value) = contract.max_allocations {
        fields.push(format!("max_allocations: {value}u32"));
    }
    if let Some(value) = contract.max_allocation_bytes {
        fields.push(format!("max_allocation_bytes: {value}u64"));
    }
    if let Some(value) = contract.max_stack_bytes {
        fields.push(format!("max_stack_bytes: {value}u64"));
    }
    if let Some(value) = contract.max_io_bytes {
        fields.push(format!("max_io_bytes: {value}u64"));
    }
    format!("bounded({})", fields.join(", "))
}

/// The canonical spelling of a string value: the escapes ADR-0137 names for the
/// characters that cannot stand for themselves, every other character as is.
pub(super) fn escape_string(value: &str) -> String {
    let mut spelled = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '\\' => spelled.push_str("\\\\"),
            '"' => spelled.push_str("\\\""),
            '\n' => spelled.push_str("\\n"),
            '\t' => spelled.push_str("\\t"),
            '\r' => spelled.push_str("\\r"),
            '\0' => spelled.push_str("\\0"),
            _ => spelled.push(character),
        }
    }
    spelled
}

pub(super) fn role_name(role: &Role) -> &'static str {
    match role {
        Role::Erg => "erg",
        Role::Abs => "abs",
        Role::Dat => "dat",
        Role::Ins => "ins",
    }
}
