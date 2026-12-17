//! Flow, concurrency, scoped `transaction`/`lock` block, step, `retry`, `catch`, and `if / else`
//! formatting for `.faro` v0.2 (`docs/lang/03-faro-v0.2-syntax-spec.md` §3.7).

use crate::fmt::{
    Formatter, MAX_WIDTH, render_attr_item, render_attr_items, render_call_arg, render_expr,
    render_field_path, render_pattern_call, render_terminal_transfer,
};
use crate::syntax::ast::AttrItem;
use crate::syntax::ast_flow::{
    CatchAction, CatchBlock, CompensateSection, ConcurrencyBlock, FlowDecl, FlowStepItem,
    ScopedBlock, StepBlock, StepDecl, StepTransfer,
};

impl Formatter {
    pub(super) fn emit_flow(&mut self, vis: &str, flow: &FlowDecl) {
        self.line(&format!(
            "{vis}flow {} for {} {{",
            flow.name,
            render_field_path(&flow.target)
        ));
        self.indent += 1;
        #[cfg(feature = "m9-stage")]
        if let Some(order) = self
            .layout
            .as_ref()
            .and_then(|l| l.sections.get(&flow.span.start))
            .cloned()
        {
            for (idx, section) in order.iter().enumerate() {
                if idx != 0 {
                    self.blank();
                }
                match section.as_str() {
                    "steps" => {
                        if let Some(steps) = &flow.steps {
                            self.emit_step_block("steps", steps);
                        }
                    }
                    "concurrency" => {
                        if let Some(conc) = &flow.concurrency {
                            self.emit_concurrency(conc);
                        }
                    }
                    _ => {
                        if let Some(comp) = &flow.compensate {
                            self.emit_compensate(comp);
                        }
                    }
                }
            }
        } else {
            self.emit_sections(flow);
        }
        #[cfg(not(feature = "m9-stage"))]
        self.emit_sections(flow);
        self.emit_comments(&flow.trailing_comments);
        self.indent -= 1;
        self.line("}");
    }

    fn emit_sections(&mut self, flow: &FlowDecl) {
        let mut emitted_section = flow.concurrency.as_ref().is_some_and(|conc| {
            self.emit_concurrency(conc);
            true
        });
        if let Some(steps) = &flow.steps {
            if emitted_section {
                self.blank();
            }
            self.emit_step_block("steps", steps);
            emitted_section = true;
        }
        if let Some(comp) = &flow.compensate {
            if emitted_section {
                self.blank();
            }
            self.emit_compensate(comp);
        }
    }

    fn emit_compensate(&mut self, comp: &CompensateSection) {
        match comp {
            CompensateSection::Pattern { comments, call, .. } => {
                self.emit_comments(comments);
                self.line(&format!("compensate = {}", render_pattern_call(call)));
            }
            CompensateSection::Steps(block) => {
                self.emit_step_block("compensate", block);
            }
        }
    }

    fn emit_concurrency(&mut self, conc: &ConcurrencyBlock) {
        #[cfg(feature = "m9-stage")]
        if self.layout.is_some() {
            self.authored_clause(
                conc.span.start,
                crate::syntax::authored::SiteRole::Concurrency,
            );
            return;
        }
        self.emit_comments(&conc.comments);
        if conc.attrs.is_empty()
            && conc.inner_comments.is_empty()
            && conc.trailing_comments.is_empty()
        {
            self.line("concurrency {}");
            return;
        }
        self.line("concurrency {");
        self.indent += 1;
        self.emit_comments(&conc.inner_comments);
        for item in &conc.attrs {
            self.line(&format!("{},", render_attr_item(item)));
        }
        self.emit_comments(&conc.trailing_comments);
        self.indent -= 1;
        self.line("}");
    }

    fn emit_step_block(&mut self, keyword: &str, block: &StepBlock) {
        self.emit_comments(&block.comments);
        self.line(&format!("{keyword} {{"));
        self.indent += 1;
        self.emit_flow_step_items(&block.items);
        self.emit_comments(&block.trailing_comments);
        self.indent -= 1;
        self.line("}");
    }

    fn emit_flow_step_items(&mut self, items: &[FlowStepItem]) {
        let mut prev_multiline = false;
        for (idx, item) in items.iter().enumerate() {
            let cur_multiline = self.is_flow_item_multiline(item);
            if idx > 0 && (prev_multiline || cur_multiline) {
                self.blank();
            }
            self.emit_flow_step_item(item);
            prev_multiline = cur_multiline;
        }
    }

    fn is_flow_item_multiline(&self, item: &FlowStepItem) -> bool {
        match item {
            FlowStepItem::Transaction(_) | FlowStepItem::Lock(_) => true,
            FlowStepItem::Step(step) => {
                #[cfg(feature = "m9-stage")]
                if self.layout.as_ref().is_some_and(|l| {
                    l.sites
                        .contains_key(&(step.span.start, crate::syntax::authored::SiteRole::Retry))
                }) {
                    return true;
                }
                !step.comments.is_empty()
                    || step.description.is_some()
                    || step.retry.is_some()
                    || step.catch.is_some()
                    || step.transfer.is_some()
                    || self.indent * 2 + render_step_call_inline(step).len() > MAX_WIDTH
            }
        }
    }

    fn emit_flow_step_item(&mut self, item: &FlowStepItem) {
        match item {
            FlowStepItem::Step(step) => self.emit_step(step),
            FlowStepItem::Transaction(block) => self.emit_scoped_block("transaction", block),
            FlowStepItem::Lock(block) => self.emit_scoped_block("lock", block),
        }
    }

    fn emit_scoped_block(&mut self, keyword: &str, block: &ScopedBlock) {
        self.emit_comments(&block.comments);
        self.emit_doc(block.description.as_deref());
        let label_prefix = block
            .label
            .as_ref()
            .map_or_else(String::new, |l| format!("{l}: "));
        self.line(&format!(
            "{label_prefix}{keyword}({}) {{",
            render_field_path(&block.target)
        ));
        self.indent += 1;
        self.emit_flow_step_items(&block.items);
        self.emit_comments(&block.trailing_comments);
        self.indent -= 1;
        self.line("}");
        self.emit_step_clauses(
            #[cfg(feature = "m9-stage")]
            block.span.start,
            block.retry.as_deref(),
            block.catch.as_ref(),
            block.transfer.as_ref(),
        );
    }

    fn emit_step(&mut self, step: &StepDecl) {
        self.emit_comments(&step.comments);
        self.emit_doc(step.description.as_deref());
        let inline = render_step_call_inline(step);
        if self.indent * 2 + inline.len() <= MAX_WIDTH {
            self.line(&inline);
        } else {
            let bind = step
                .bind
                .as_ref()
                .map_or_else(String::new, |b| format!("let {b} = "));
            self.line(&format!(
                "{}: {bind}{}(",
                step.name,
                render_field_path(&step.callee)
            ));
            self.indent += 1;
            for arg in &step.args {
                self.line(&format!("{},", render_call_arg(arg)));
            }
            self.indent -= 1;
            self.line(")");
        }
        self.emit_step_clauses(
            #[cfg(feature = "m9-stage")]
            step.span.start,
            step.retry.as_deref(),
            step.catch.as_ref(),
            step.transfer.as_ref(),
        );
    }

    fn emit_step_clauses(
        &mut self,
        #[cfg(feature = "m9-stage")] owner: usize,
        retry: Option<&[AttrItem]>,
        catch: Option<&CatchBlock>,
        transfer: Option<&StepTransfer>,
    ) {
        self.indent += 1;
        #[cfg(feature = "m9-stage")]
        self.authored_clause(owner, crate::syntax::authored::SiteRole::Retry);
        if let Some(attrs) = retry {
            self.line(&format!("retry({})", render_attr_items(attrs)));
        }
        if let Some(catch_block) = catch {
            self.emit_catch_block(catch_block);
        }
        if let Some(transfer) = transfer {
            self.emit_step_transfer(transfer);
        }
        self.indent -= 1;
    }

    fn emit_catch_block(&mut self, catch_block: &CatchBlock) {
        self.line("catch {");
        self.indent += 1;
        for arm in &catch_block.arms {
            self.emit_comments(&arm.comments);
            let tags = arm.tags.join(" | ");
            let rhs = match &arm.action {
                CatchAction::Rethrow => "rethrow".to_owned(),
                CatchAction::Transfer(t) => render_terminal_transfer(t),
            };
            self.line(&format!("{tags} => {rhs}"));
        }
        self.emit_comments(&catch_block.trailing_comments);
        self.indent -= 1;
        self.line("}");
    }

    fn emit_step_transfer(&mut self, transfer: &StepTransfer) {
        match transfer {
            StepTransfer::Terminal(t) => self.line(&render_terminal_transfer(t)),
            StepTransfer::IfElse {
                branches,
                else_branch,
            } => {
                for (idx, (cond, target)) in branches.iter().enumerate() {
                    let prefix = if idx == 0 { "if" } else { "} else if" };
                    self.line(&format!("{prefix} {} {{", render_expr(cond)));
                    self.indent += 1;
                    self.line(&render_terminal_transfer(target));
                    self.indent -= 1;
                }
                self.line("} else {");
                self.indent += 1;
                self.line(&render_terminal_transfer(else_branch));
                self.indent -= 1;
                self.line("}");
            }
        }
    }
}

fn render_step_call_inline(step: &StepDecl) -> String {
    let bind = step
        .bind
        .as_ref()
        .map_or_else(String::new, |b| format!("let {b} = "));
    let args = step
        .args
        .iter()
        .map(render_call_arg)
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "{}: {bind}{}({args})",
        step.name,
        render_field_path(&step.callee)
    )
}
