//! Finds the positions of an annotated program that name a type and carry no
//! identity (REQ-TYPE-0025). A position whose spelling no declaration answers
//! carries the diagnostic identity `Unknown`, which is an identity; only a
//! position that annotation never reached has none.

use actus::ast::{
    Argument, Block, CaseBody, EnumPayload, Expr, GenericParam, GenericParamKind, IfBranch,
    PackStorage, Param, Pattern, Place, Program, ReturnType, Stmt, TopLevelDecl, TypeName,
};

/// Descriptions of every type position of `program` that has no identity.
pub fn unresolved_positions(program: &Program) -> Vec<String> {
    let mut walker = Walker { owner: String::new(), found: Vec::new() };
    for declaration in &program.declarations {
        walker.declaration(declaration);
    }
    walker.found
}

struct Walker {
    owner: String,
    found: Vec<String>,
}

impl Walker {
    fn name(&mut self, what: &str, type_name: &TypeName) {
        if type_name.resolved.is_none() {
            self.found.push(format!("{}: {what} `{}`", self.owner, type_name.name));
        }
        for argument in &type_name.arguments {
            self.name(what, argument);
        }
    }

    fn declaration(&mut self, declaration: &TopLevelDecl) {
        match declaration {
            TopLevelDecl::Constant(value) => {
                self.owner = format!("const {}", value.name);
                self.name("type", &value.ty);
                self.expr(&value.initializer);
            }
            TopLevelDecl::Verb(value) => {
                self.owner = format!("verb {}", value.name);
                self.generics(&value.generic_parameters);
                self.callable(&value.params, value.return_type.as_ref());
                self.block(&value.body);
            }
            TopLevelDecl::ExternalVerb(value) => {
                self.owner = format!("extern {}", value.name);
                self.generics(&value.generic_parameters);
                self.callable(&value.params, value.return_type.as_ref());
            }
            TopLevelDecl::Struct(value) => {
                self.owner = format!("struct {}", value.name);
                if value.identity.is_none() {
                    self.found.push(format!("{}: declaration", self.owner));
                }
                self.generics(&value.generic_parameters);
                value.fields.iter().for_each(|field| self.name("field", &field.ty));
            }
            TopLevelDecl::Enum(value) => {
                self.owner = format!("enum {}", value.name);
                if value.identity.is_none() {
                    self.found.push(format!("{}: declaration", self.owner));
                }
                self.generics(&value.generic_parameters);
                for variant in &value.variants {
                    match &variant.payload {
                        EnumPayload::Unit => {}
                        EnumPayload::Tuple(types) => {
                            types.iter().for_each(|ty| self.name("payload", ty));
                        }
                        EnumPayload::Struct(fields) => {
                            fields.iter().for_each(|field| self.name("payload", &field.ty));
                        }
                    }
                }
            }
            TopLevelDecl::Pack(value) => self.pack(value),
            TopLevelDecl::Role(value) => {
                self.owner = format!("role {}", value.name);
                if value.identity.is_none() {
                    self.found.push(format!("{}: declaration", self.owner));
                }
                for method in &value.methods {
                    self.callable(&method.params, method.return_type.as_ref());
                }
            }
            TopLevelDecl::Perform(value) => {
                self.owner = format!("perform {}", value.role_name);
                self.name("target", &value.target);
                match &value.role_type {
                    Some(role) => self.name("role", role),
                    None if value.role_name == "Drop" => {}
                    None => self.found.push(format!("{}: role", self.owner)),
                }
                for method in &value.methods {
                    self.generics(&method.generic_parameters);
                    self.callable(&method.params, method.return_type.as_ref());
                    self.block(&method.body);
                }
            }
            TopLevelDecl::Serialize(value) => {
                self.owner = format!("serialize {}", value.name);
                self.name("source", &value.source_type);
            }
            TopLevelDecl::OpenSibling(_) | TopLevelDecl::Import(_) => {}
        }
    }

    fn pack(&mut self, value: &actus::ast::PackDecl) {
        self.owner = format!("pack {}", value.name);
        if value.identity.is_none() {
            self.found.push(format!("{}: declaration", self.owner));
        }
        for field in &value.fields {
            self.name("field", &field.ty);
            if let Some(default_value) = &field.default_value {
                self.expr(default_value);
            }
        }
        match &value.storage {
            PackStorage::Scalar(storage) => self.name("storage", storage),
            PackStorage::ByteArray { type_name, element, .. } => {
                self.name("storage", type_name);
                self.name("element", element);
            }
        }
    }

    fn generics(&mut self, generics: &[GenericParam]) {
        for parameter in generics {
            if let Some(bound) = &parameter.bound {
                self.name("bound", bound);
            }
            parameter.bounds.iter().for_each(|bound| self.name("bound", bound));
            if let GenericParamKind::Const { domain } = &parameter.kind {
                self.name("domain", domain);
            }
        }
    }

    fn callable(&mut self, params: &[Param], return_type: Option<&ReturnType>) {
        params.iter().for_each(|param| self.name("parameter", &param.ty));
        if let Some(return_type) = return_type {
            self.name("return", &return_type.ty);
        }
    }

    fn block(&mut self, block: &Block) {
        block.statements.iter().for_each(|statement| self.statement(statement));
    }

    fn statement(&mut self, statement: &Stmt) {
        match statement {
            Stmt::OwnerDecl { resolved_type, initializer, ty, .. } => {
                match resolved_type {
                    Some(type_name) => self.name("binding", type_name),
                    None if ty.is_some() => self.found.push(format!("{}: binding", self.owner)),
                    None => {}
                }
                self.expr(initializer);
            }
            Stmt::Assignment { target, value, .. }
            | Stmt::CompoundAssignment { target, value, .. } => {
                self.place(target);
                self.expr(value);
            }
            Stmt::Expression { expression, .. } => self.expr(expression),
            Stmt::If { condition, then_branch, else_branch, .. } => {
                self.expr(condition);
                self.block(then_branch);
                self.branch(else_branch.as_ref());
            }
            Stmt::Return { value, .. } => value.iter().for_each(|value| self.expr(value)),
            Stmt::Loop(block) | Stmt::Block(block) => self.block(block),
            Stmt::ForRange { start, end, body, .. } => {
                self.expr(start);
                self.expr(end);
                self.block(body);
            }
            Stmt::ForArray { collection, body, .. } => {
                self.expr(collection);
                self.block(body);
            }
            Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Drop { .. } => {}
        }
    }

    fn place(&mut self, place: &Place) {
        match place {
            Place::Binding { .. } => {}
            Place::Field { object, .. } => self.place(object),
            Place::Index { target, index, .. } => {
                self.place(target);
                self.expr(index);
            }
        }
    }

    fn branch(&mut self, branch: Option<&IfBranch>) {
        match branch {
            Some(IfBranch::Block(block)) => self.block(block),
            Some(IfBranch::ElseIf(expression)) => self.expr(expression),
            None => {}
        }
    }

    fn arguments(&mut self, arguments: &[Argument]) {
        arguments.iter().for_each(|argument| self.expr(&argument.expression));
    }

    fn expr(&mut self, expression: &Expr) {
        match expression {
            Expr::Identifier { .. }
            | Expr::Integer { .. }
            | Expr::BoolLiteral { .. }
            | Expr::FloatLiteral { .. }
            | Expr::StringLiteral { .. } => {}
            Expr::BufferLiteral { length: inner, .. }
            | Expr::Grouping { expression: inner, .. }
            | Expr::Unary { expression: inner, .. }
            | Expr::Borrow { expression: inner, .. }
            | Expr::Try { expression: inner, .. } => self.expr(inner),
            Expr::Cast { expression, target, .. } => {
                self.name("cast", target);
                self.expr(expression);
            }
            Expr::Binary { left, right, .. } => {
                self.expr(left);
                self.expr(right);
            }
            Expr::Call { resolved_type, generic_arguments, arguments, .. } => {
                resolved_type.iter().for_each(|ty| self.name("call", ty));
                generic_arguments.iter().for_each(|ty| self.name("generic argument", ty));
                self.arguments(arguments);
            }
            Expr::DottedCall { target, arguments, .. } => {
                self.expr(target);
                self.arguments(arguments);
            }
            Expr::Constructor { enum_type, arguments, .. } => {
                self.name("constructor", enum_type);
                self.arguments(arguments);
            }
            Expr::StructLit { type_arguments, resolved_type, fields, .. } => {
                type_arguments.iter().for_each(|ty| self.name("literal argument", ty));
                resolved_type.iter().for_each(|ty| self.name("literal", ty));
                fields.iter().for_each(|field| self.expr(&field.value));
            }
            Expr::FieldAccess { object, resolved_type, .. } => {
                resolved_type.iter().for_each(|ty| self.name("access", ty));
                self.expr(object);
            }
            Expr::Index { target, index, .. } => {
                self.expr(target);
                self.expr(index);
            }
            Expr::Case { subject, branches, .. } => {
                self.expr(subject);
                for branch in branches {
                    self.pattern(&branch.pattern);
                    branch.guard.iter().for_each(|guard| self.expr(guard));
                    match &branch.body {
                        CaseBody::Expression(value) => self.expr(value),
                        CaseBody::Block(block) => self.block(block),
                    }
                }
            }
            Expr::If { condition, then_branch, else_branch, .. } => {
                self.expr(condition);
                self.block(then_branch);
                self.branch(else_branch.as_ref());
            }
        }
    }

    fn pattern(&mut self, pattern: &Pattern) {
        if let Pattern::Variant { enum_type, enum_name, .. } = pattern {
            match enum_type {
                Some(type_name) => self.name("pattern", type_name),
                None => self.found.push(format!("{}: pattern `{enum_name}`", self.owner)),
            }
        }
    }
}
