//! The parts that a struct literal or a constructor takes over.

use crate::ast::Expr;
use crate::lexer::SourceSpan;
use crate::semantic::analyzer::Analyzer;
use crate::semantic::errors::SemanticError;
use crate::semantic::history::OwnershipCause;

impl Analyzer {
    /// Runs `visit`, the analysis of the parts of a struct literal or of a constructor, and then
    /// takes the parts that are generated locals over. The literal holds them once all of its
    /// parts were evaluated; until then the locals own them, so a part that leaves the verb or
    /// the loop releases them.
    /// REQ-CLEAN-0091
    pub(in crate::semantic) fn take_parts(
        &mut self,
        visit: impl FnOnce(&mut Self) -> Result<(), SemanticError>,
    ) -> Result<(), SemanticError> {
        self.taken_parts.push(Vec::new());
        let visited = visit(self);
        let parts = self.taken_parts.pop().unwrap_or_default();
        visited?;
        for (part, span, cause) in parts {
            self.consume_owned_source(&part, span, cause)?;
        }
        Ok(())
    }

    /// Takes over `part`, the value of a field or a payload. A generated local is taken once the
    /// other parts were evaluated; any other source is taken where it is written.
    /// REQ-CLEAN-0091
    pub(in crate::semantic) fn take_part(
        &mut self,
        part: &Expr,
        span: SourceSpan,
        cause: OwnershipCause,
    ) -> Result<(), SemanticError> {
        if let Expr::Identifier { name, span: at } = part
            && self.binding(name, *at).is_ok_and(|index| self.generated_bindings.contains(&index))
            && let Some(parts) = self.taken_parts.last_mut()
        {
            parts.push((part.clone(), span, cause));
            return Ok(());
        }
        self.consume_owned_source(part, span, cause)
    }
}
