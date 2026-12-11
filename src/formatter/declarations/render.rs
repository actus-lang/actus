use super::super::{Formatter, role_name};

impl Formatter<'_> {
    fn metadata(&mut self, metadata: &[crate::ast::MetaAttribute]) {
        let mut index = 0;
        while index < metadata.len() {
            if let crate::ast::MetaAttribute::Effect(effect) = metadata[index] {
                self.line_indent();
                self.output.push_str("meta effect(\"");
                self.output.push_str(effect.name());
                self.output.push('"');
                index += 1;
                while index < metadata.len() {
                    let crate::ast::MetaAttribute::Effect(effect) = metadata[index] else { break };
                    self.output.push_str(", \"");
                    self.output.push_str(effect.name());
                    self.output.push('"');
                    index += 1;
                }
                self.output.push_str(")\n");
                continue;
            }
            if let crate::ast::MetaAttribute::Capability(capability) = metadata[index] {
                self.line_indent();
                self.output.push_str("meta capability(\"");
                self.output.push_str(capability.name());
                self.output.push('"');
                index += 1;
                while index < metadata.len() {
                    let crate::ast::MetaAttribute::Capability(capability) = metadata[index] else {
                        break;
                    };
                    self.output.push_str(", \"");
                    self.output.push_str(capability.name());
                    self.output.push('"');
                    index += 1;
                }
                self.output.push_str(")\n");
                continue;
            }
            self.line_indent();
            self.output.push_str("meta ");
            let text = self.meta_text(&metadata[index]);
            self.output.push_str(&text);
            self.output.push('\n');
            index += 1;
        }
    }

    pub(in crate::formatter) fn serialize_definition(
        &mut self,
        definition: &crate::ast::SerializeDecl,
    ) {
        self.documentation(definition.doc.as_deref());
        if definition.is_open {
            self.output.push_str("open ");
        }
        self.output.push_str("serialize ");
        self.output.push_str(&definition.name);
        self.output.push_str(" from ");
        self.type_name(&definition.source_type);
        self.output.push_str(" {\n    layout ");
        self.output.push_str(match definition.endianness {
            crate::ast::LayoutEndianness::Little => "little",
            crate::ast::LayoutEndianness::Big => "big",
        });
        self.output.push_str(";\n");
        for section in &definition.sections {
            self.output.push_str("    ");
            match section {
                crate::ast::SerializeSection::Version { ty, offset, .. } => {
                    self.output.push_str("version ");
                    self.type_name(ty);
                    self.output.push_str(" at ");
                    self.output.push_str(&offset.to_string());
                }
                crate::ast::SerializeSection::Payload { offset, length, .. } => {
                    self.output.push_str("payload bytes at ");
                    self.output.push_str(&offset.to_string());
                    self.output.push_str(" length ");
                    self.output.push_str(&length.to_string());
                }
                crate::ast::SerializeSection::Checksum { start, end, offset, .. } => {
                    self.output.push_str("checksum crc32 over ");
                    self.output.push_str(&start.to_string());
                    self.output.push_str(" .. ");
                    self.output.push_str(&end.to_string());
                    self.output.push_str(" at ");
                    self.output.push_str(&offset.to_string());
                }
            }
            self.output.push_str(";\n");
        }
        self.output.push('}');
    }

    pub(in crate::formatter) fn role_definition(&mut self, role: &crate::ast::RoleDecl) {
        self.documentation(role.doc.as_deref());
        if role.is_open {
            self.output.push_str("open ");
        }
        self.output.push_str("role ");
        self.output.push_str(&role.name);
        self.output.push_str(" {");
        self.indent += 1;
        for (index, method) in role.methods.iter().enumerate() {
            self.output.push('\n');
            if self.render_ast_docs && method.doc.is_some() {
                self.skip_comments_before(method.span.start);
            } else {
                self.emit_comments_before(method.span.start);
            }
            self.documentation(method.doc.as_deref());
            self.metadata(&method.metadata);
            self.line_indent();
            self.output.push_str("verb ");
            self.output.push_str(&method.name);
            self.signature(&method.params, &method.return_type, 1);
            self.output.push(';');
            self.emit_trailing_comments(next_start(
                &role.methods,
                index,
                role.span.end,
                |method| method.span.start,
            ));
        }
        self.indent -= 1;
        if role.methods.is_empty() {
            self.output.push_str(" }");
        } else {
            self.output.push('\n');
            self.line_indent();
            self.output.push('}');
        }
    }

    pub(in crate::formatter) fn perform_definition(&mut self, perform: &crate::ast::PerformDecl) {
        self.documentation(perform.doc.as_deref());
        if perform.is_open {
            self.output.push_str("open ");
        }
        self.output.push_str("perform ");
        self.output.push_str(&perform.role_name);
        self.output.push_str(" for ");
        self.type_name(&perform.target);
        self.output.push_str(" {");
        if perform.methods.is_empty() {
            self.output.push_str(" }");
            return;
        }
        self.indent += 1;
        for method in &perform.methods {
            self.output.push('\n');
            if self.render_ast_docs && method.doc.is_some() {
                self.skip_comments_before(method.span.start);
            } else {
                self.emit_comments_before(method.span.start);
            }
            self.verb(method);
        }
        self.indent -= 1;
        self.output.push('\n');
        self.line_indent();
        self.output.push('}');
    }

    pub(in crate::formatter) fn verb(&mut self, verb: &crate::ast::VerbDecl) {
        self.verb_documentation(verb.doc.as_deref(), verb.contract.as_ref());
        self.metadata(&verb.metadata);
        if self.indent > 0 {
            self.line_indent();
        }
        if verb.is_open {
            self.output.push_str("open ");
        }
        self.output.push_str("verb ");
        self.output.push_str(&verb.name);
        self.generic_parameters(&verb.generic_parameters);
        self.signature(&verb.params, &verb.return_type, 2);
        self.output.push(' ');
        self.block(&verb.body);
    }

    pub(in crate::formatter) fn external_verb(&mut self, verb: &crate::ast::ExternalVerbDecl) {
        self.verb_documentation(verb.doc.as_deref(), verb.contract.as_ref());
        self.metadata(&verb.metadata);
        if verb.is_open {
            self.output.push_str("open ");
        }
        if verb.unsafe_boundary {
            self.output.push_str("unsafe ");
        }
        if let Some(abi) = verb.abi {
            self.output.push_str("extern \"");
            self.output.push_str(abi.name());
            self.output.push_str("\" ");
        }
        self.output.push_str("verb ");
        self.output.push_str(&verb.name);
        self.generic_parameters(&verb.generic_parameters);
        self.signature(&verb.params, &verb.return_type, 1);
        self.output.push(';');
    }

    fn verb_documentation(
        &mut self,
        documentation: Option<&str>,
        contract: Option<&crate::ast::VerbContract>,
    ) {
        let Some(contract) = contract else {
            self.documentation(documentation);
            return;
        };
        let order = [
            crate::ast::VerbContractSectionKind::Purpose,
            crate::ast::VerbContractSectionKind::Inputs,
            crate::ast::VerbContractSectionKind::Outputs,
            crate::ast::VerbContractSectionKind::Ownership,
            crate::ast::VerbContractSectionKind::Invariants,
            crate::ast::VerbContractSectionKind::Errors,
            crate::ast::VerbContractSectionKind::SideEffects,
            crate::ast::VerbContractSectionKind::Abi,
        ];
        let mut rendered = String::from("contract:");
        for kind in order {
            let Some(section) = contract.sections.iter().find(|section| section.kind == kind)
            else {
                continue;
            };
            rendered.push('\n');
            rendered.push_str(contract_section_name(kind));
            rendered.push(':');
            if !section.text.is_empty() {
                rendered.push('\n');
                rendered.push_str(&section.text);
            }
        }
        self.documentation(Some(&rendered));
    }

    pub(in crate::formatter) fn struct_definition(&mut self, definition: &crate::ast::StructDef) {
        self.documentation(definition.doc.as_deref());
        self.metadata(&definition.metadata);
        if definition.is_open {
            self.output.push_str("open ");
        }
        self.output.push_str("struct ");
        self.output.push_str(&definition.name);
        self.generic_parameters(&definition.generic_parameters);
        self.output.push_str(" {");
        if !definition.fields.is_empty() {
            self.output.push('\n');
            self.indent += 1;
            for (index, field) in definition.fields.iter().enumerate() {
                if self.render_ast_docs && field.doc.is_some() {
                    self.skip_comments_before(field.span.start);
                } else {
                    self.emit_comments_before(field.span.start);
                }
                self.documentation(field.doc.as_deref());
                self.line_indent();
                self.output.push_str(match field.role {
                    crate::ast::StructFieldRole::Value => "",
                    crate::ast::StructFieldRole::Erg => "erg ",
                    crate::ast::StructFieldRole::Abs => "abs ",
                    crate::ast::StructFieldRole::Ins => "ins ",
                });
                self.output.push_str(&field.name);
                self.output.push_str(": ");
                self.type_name(&field.ty);
                self.output.push(',');
                self.emit_trailing_comments(next_start(
                    &definition.fields,
                    index,
                    definition.span.end,
                    |field| field.span.start,
                ));
                self.output.push('\n');
            }
            self.indent -= 1;
            self.line_indent();
        }
        self.output.push('}');
    }

    pub(in crate::formatter) fn enum_definition(&mut self, definition: &crate::ast::EnumDef) {
        self.documentation(definition.doc.as_deref());
        self.metadata(&definition.metadata);
        if definition.is_open {
            self.output.push_str("open ");
        }
        self.output.push_str("enum ");
        self.output.push_str(&definition.name);
        self.generic_parameters(&definition.generic_parameters);
        self.output.push_str(" {");
        if !definition.variants.is_empty() {
            self.output.push('\n');
            self.indent += 1;
            for (index, variant) in definition.variants.iter().enumerate() {
                if self.render_ast_docs && variant.doc.is_some() {
                    self.skip_comments_before(variant.span.start);
                } else {
                    self.emit_comments_before(variant.span.start);
                }
                self.documentation(variant.doc.as_deref());
                self.line_indent();
                self.enum_variant(variant);
                self.output.push(',');
                self.emit_trailing_comments(next_start(
                    &definition.variants,
                    index,
                    definition.span.end,
                    |variant| variant.span.start,
                ));
                self.output.push('\n');
            }
            self.indent -= 1;
            self.line_indent();
        }
        self.output.push('}');
    }

    fn enum_variant(&mut self, variant: &crate::ast::EnumVariant) {
        self.output.push_str(&variant.name);
        match &variant.payload {
            crate::ast::EnumPayload::Unit => {}
            crate::ast::EnumPayload::Tuple(types) => self.enum_tuple_payload(types),
            crate::ast::EnumPayload::Struct(fields) => self.enum_struct_payload(fields),
        }
    }

    fn enum_tuple_payload(&mut self, types: &[crate::ast::TypeName]) {
        self.output.push('(');
        for (index, ty) in types.iter().enumerate() {
            if index > 0 {
                self.output.push_str(", ");
            }
            self.type_name(ty);
        }
        self.output.push(')');
    }

    fn enum_struct_payload(&mut self, fields: &[crate::ast::EnumField]) {
        self.output.push_str(" { ");
        for (index, field) in fields.iter().enumerate() {
            if index > 0 {
                self.output.push_str(", ");
            }
            self.output.push_str(&field.name);
            self.output.push_str(": ");
            self.type_name(&field.ty);
        }
        self.output.push_str(" }");
    }

    pub(in crate::formatter) fn pack_definition(&mut self, definition: &crate::ast::PackDecl) {
        self.documentation(definition.doc.as_deref());
        self.metadata(&definition.metadata);
        self.line_indent();
        if definition.is_open {
            self.output.push_str("open ");
        }
        self.output.push_str("pack ");
        self.output.push_str(&definition.name);
        self.output.push_str(" {");
        self.output.push('\n');
        self.indent += 1;
        self.pack_storage(definition);
        self.line_indent();
        self.output.push_str("layout ");
        self.output.push_str(match definition.endianness {
            crate::ast::LayoutEndianness::Little => "little",
            crate::ast::LayoutEndianness::Big => "big",
        });
        self.output.push_str(";\n");
        self.line_indent();
        self.output.push_str("fields {");
        self.output.push('\n');
        self.indent += 1;
        self.pack_fields(definition);
        self.indent -= 1;
        self.line_indent();
        self.output.push_str("}\n");
        self.indent -= 1;
        self.line_indent();
        self.output.push('}');
    }

    fn pack_storage(&mut self, definition: &crate::ast::PackDecl) {
        if self.render_ast_docs && definition.storage_doc.is_some() {
            self.skip_comments_before(definition.storage.span().start);
        } else {
            self.emit_comments_before(definition.storage.span().start);
        }
        self.documentation(definition.storage_doc.as_deref());
        self.line_indent();
        self.output.push_str("erg ");
        self.output.push_str(&definition.storage_name);
        self.output.push_str(": ");
        self.type_name(definition.storage.type_name());
        self.output.push_str(";\n");
    }

    fn pack_fields(&mut self, definition: &crate::ast::PackDecl) {
        for (index, field) in definition.fields.iter().enumerate() {
            if self.render_ast_docs && field.doc.is_some() {
                self.skip_comments_before(field.span.start);
            } else {
                self.emit_comments_before(field.span.start);
            }
            self.documentation(field.doc.as_deref());
            self.line_indent();
            self.output.push_str(role_name(&field.role));
            self.output.push(' ');
            self.output.push_str(&field.name);
            self.output.push_str(": ");
            self.type_name(&field.ty);
            self.output.push_str(" at ");
            self.output.push_str(field.offset_name.as_deref().unwrap_or(""));
            if field.offset_name.is_none() {
                self.output.push_str(&field.offset.to_string());
            }
            if let Some(default_value) = &field.default_value {
                self.output.push_str(" = ");
                self.expression(default_value);
            }
            self.output.push(';');
            self.emit_trailing_comments(next_start(
                &definition.fields,
                index,
                definition.span.end,
                |field| field.span.start,
            ));
            self.output.push('\n');
        }
    }

    pub(in crate::formatter) fn open_sibling(&mut self, sibling: &crate::ast::OpenSiblingDecl) {
        self.documentation(sibling.doc.as_deref());
        self.output.push_str(if sibling.unit { "open unit " } else { "open " });
        self.output.push_str(&sibling.name);
        self.output.push(';');
    }
}

/// Where the item after `items[index]` starts, or `end` after the last one.
fn next_start<Item>(
    items: &[Item],
    index: usize,
    end: usize,
    start: impl Fn(&Item) -> usize,
) -> usize {
    items.get(index + 1).map_or(end, start)
}

fn contract_section_name(kind: crate::ast::VerbContractSectionKind) -> &'static str {
    match kind {
        crate::ast::VerbContractSectionKind::Purpose => "purpose",
        crate::ast::VerbContractSectionKind::Inputs => "inputs",
        crate::ast::VerbContractSectionKind::Outputs => "outputs",
        crate::ast::VerbContractSectionKind::Ownership => "ownership",
        crate::ast::VerbContractSectionKind::Invariants => "invariants",
        crate::ast::VerbContractSectionKind::Errors => "errors",
        crate::ast::VerbContractSectionKind::SideEffects => "side_effects",
        crate::ast::VerbContractSectionKind::Abi => "abi",
    }
}
