use super::parser::ASTParser;

#[derive(Debug, Clone, PartialEq)]
pub enum FStringPart {
    Literal(String),
    Expr(ExprAST),
}

/// Abstract Syntax Tree (AST) for pre-compiled Kaitai Struct expressions
#[derive(Debug, Clone, PartialEq)]
pub enum ExprAST {
    Number(i64),
    UnsignedNumber(u64),
    Float(f64),
    Str(String),
    FString(Vec<FStringPart>),
    Bool(bool),
    Null,
    Array(Vec<ExprAST>),
    Identifier(String),
    SizeofType(String),
    Cast {
        base: Box<ExprAST>,
        target_type: String,
    },
    MemberAccess {
        base: Box<ExprAST>,
        member: String,
        is_enum: bool,
    },
    IndexAccess {
        base: Box<ExprAST>,
        index: Box<ExprAST>,
    },
    MethodCall {
        base: Box<ExprAST>,
        method: String,
        args: Vec<ExprAST>,
    },
    Unary {
        op: UnaryOp,
        operand: Box<ExprAST>,
    },
    Binary {
        op: BinaryOp,
        left: Box<ExprAST>,
        right: Box<ExprAST>,
    },
    Ternary {
        cond: Box<ExprAST>,
        then_branch: Box<ExprAST>,
        else_branch: Box<ExprAST>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Not,
    Neg,
    BitNot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Shl,
    Shr,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    BitAnd,
    BitOr,
    BitXor,
    LogicalAnd,
    LogicalOr,
}

impl ExprAST {
    pub fn compile(expr: &str) -> Option<ExprAST> {
        let trimmed = expr.trim();
        if trimmed.is_empty() {
            return None;
        }
        let mut parser = ASTParser::new(trimmed);
        Some(parser.parse_expression())
    }

    pub fn collect_identifiers(&self, out: &mut Vec<String>) {
        match self {
            ExprAST::Identifier(id) => {
                if !matches!(
                    id.as_str(),
                    "true" | "false" | "null" | "_io" | "_root" | "_parent" | "_index" | "_sizeof" | "_"
                ) && !out.contains(id)
                {
                    out.push(id.clone());
                }
            }
            ExprAST::FString(parts) => {
                for part in parts {
                    if let FStringPart::Expr(expr) = part {
                        expr.collect_identifiers(out);
                    }
                }
            }
            ExprAST::Array(items) => {
                for item in items {
                    item.collect_identifiers(out);
                }
            }
            ExprAST::Cast { base, .. } => base.collect_identifiers(out),
            ExprAST::MemberAccess { base, is_enum, .. } => {
                if !*is_enum {
                    base.collect_identifiers(out);
                }
            }
            ExprAST::IndexAccess { base, index } => {
                base.collect_identifiers(out);
                index.collect_identifiers(out);
            }
            ExprAST::MethodCall { base, args, .. } => {
                base.collect_identifiers(out);
                for arg in args {
                    arg.collect_identifiers(out);
                }
            }
            ExprAST::Unary { operand, .. } => operand.collect_identifiers(out),
            ExprAST::Binary { left, right, .. } => {
                left.collect_identifiers(out);
                right.collect_identifiers(out);
            }
            ExprAST::Ternary {
                cond,
                then_branch,
                else_branch,
            } => {
                cond.collect_identifiers(out);
                then_branch.collect_identifiers(out);
                else_branch.collect_identifiers(out);
            }
            ExprAST::Number(_)
            | ExprAST::UnsignedNumber(_)
            | ExprAST::Float(_)
            | ExprAST::Str(_)
            | ExprAST::Bool(_)
            | ExprAST::Null
            | ExprAST::SizeofType(_) => {}
        }
    }

    fn count_parent_chain(expr: &ExprAST) -> Option<usize> {
        match expr {
            ExprAST::Identifier(id) if id == "_parent" => Some(1),
            ExprAST::Cast { base, .. } => Self::count_parent_chain(base),
            ExprAST::MemberAccess { base, member, is_enum: false } if member == "_parent" => Self::count_parent_chain(base).map(|n| n + 1),
            _ => None,
        }
    }

    pub fn collect_parent_refs(&self, out: &mut Vec<(usize, String)>) {
        match self {
            ExprAST::MemberAccess { base, member, is_enum: false } => {
                if let Some(hops) = Self::count_parent_chain(base)
                    && !member.starts_with('_')
                {
                    let entry = (hops, member.clone());
                    if !out.contains(&entry) {
                        out.push(entry);
                    }
                    return;
                }
                base.collect_parent_refs(out);
            }
            ExprAST::FString(parts) => {
                for part in parts {
                    if let FStringPart::Expr(expr) = part {
                        expr.collect_parent_refs(out);
                    }
                }
            }
            ExprAST::Array(items) => {
                for item in items {
                    item.collect_parent_refs(out);
                }
            }
            ExprAST::Cast { base, .. } => base.collect_parent_refs(out),
            ExprAST::IndexAccess { base, index } => {
                base.collect_parent_refs(out);
                index.collect_parent_refs(out);
            }
            ExprAST::MethodCall { base, args, .. } => {
                base.collect_parent_refs(out);
                for arg in args {
                    arg.collect_parent_refs(out);
                }
            }
            ExprAST::Unary { operand, .. } => operand.collect_parent_refs(out),
            ExprAST::Binary { left, right, .. } => {
                left.collect_parent_refs(out);
                right.collect_parent_refs(out);
            }
            ExprAST::Ternary {
                cond,
                then_branch,
                else_branch,
            } => {
                cond.collect_parent_refs(out);
                then_branch.collect_parent_refs(out);
                else_branch.collect_parent_refs(out);
            }
            _ => {}
        }
    }

    pub fn collect_root_refs(&self, out: &mut Vec<String>) {
        match self {
            ExprAST::MemberAccess { base, member, is_enum: false } => {
                if let ExprAST::Identifier(id) = &**base
                    && id == "_root"
                    && !member.starts_with('_')
                {
                    if !out.contains(member) {
                        out.push(member.clone());
                    }
                    return;
                }
                base.collect_root_refs(out);
            }
            ExprAST::FString(parts) => {
                for part in parts {
                    if let FStringPart::Expr(expr) = part {
                        expr.collect_root_refs(out);
                    }
                }
            }
            ExprAST::Array(items) => {
                for item in items {
                    item.collect_root_refs(out);
                }
            }
            ExprAST::Cast { base, .. } => base.collect_root_refs(out),
            ExprAST::IndexAccess { base, index } => {
                base.collect_root_refs(out);
                index.collect_root_refs(out);
            }
            ExprAST::MethodCall { base, args, .. } => {
                base.collect_root_refs(out);
                for arg in args {
                    arg.collect_root_refs(out);
                }
            }
            ExprAST::Unary { operand, .. } => operand.collect_root_refs(out),
            ExprAST::Binary { left, right, .. } => {
                left.collect_root_refs(out);
                right.collect_root_refs(out);
            }
            ExprAST::Ternary {
                cond,
                then_branch,
                else_branch,
            } => {
                cond.collect_root_refs(out);
                then_branch.collect_root_refs(out);
                else_branch.collect_root_refs(out);
            }
            _ => {}
        }
    }
}
