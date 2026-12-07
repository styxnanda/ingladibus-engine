//! Type checking and bytecode generation.

use std::collections::BTreeMap;

use crate::builtins::{Kind, find_builtin};
use crate::eval::AssignOp;
use crate::parse::{Ast, BinOp, CompKind, Stmt, parse_expr, parse_stmt};

/// A load-time error with the byte offset inside the expression.
#[derive(Clone, Eq, PartialEq, Debug)]
pub struct ExprError {
    /// Byte offset in the source text.
    pub pos: usize,
    /// What is wrong.
    pub msg: String,
}

impl ExprError {
    pub(crate) fn new(pos: usize, msg: impl Into<String>) -> Self {
        ExprError {
            pos,
            msg: msg.into(),
        }
    }
}

impl std::fmt::Display for ExprError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} (at character {})", self.msg, self.pos)
    }
}

impl std::error::Error for ExprError {}

/// The context roots an expression may use.
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Debug)]
pub enum Root {
    /// The person the expression is about.
    SelfP,
    /// The other person in a social action.
    Target,
    /// Storylet role a.
    A,
    /// Storylet role b.
    B,
    /// The element inside `where`.
    It,
    /// The world.
    World,
    /// The settlement of `self` (or `a`).
    Place,
    /// The household of `self` (or `a`).
    Household,
}

impl Root {
    fn from_name(n: &str) -> Option<Root> {
        Some(match n {
            "self" => Root::SelfP,
            "target" => Root::Target,
            "a" => Root::A,
            "b" => Root::B,
            "it" => Root::It,
            "world" => Root::World,
            "settlement" | "place" => Root::Place,
            "household" => Root::Household,
            _ => return None,
        })
    }

    fn kind(self) -> Kind {
        match self {
            Root::World => Kind::World,
            Root::Place => Kind::Place,
            Root::Household => Kind::Household,
            _ => Kind::Person,
        }
    }
}

/// Which roots a given kind of expression can see.
#[derive(Copy, Clone, Debug)]
pub struct Ctx {
    /// Allowed roots (`It` is always allowed inside `where`).
    pub roots: &'static [Root],
}

impl Ctx {
    /// Action context: self, target, world, settlement, household.
    pub const ACTION: Ctx = Ctx {
        roots: &[
            Root::SelfP,
            Root::Target,
            Root::World,
            Root::Place,
            Root::Household,
        ],
    };
    /// Person context: self, world, settlement, household.
    pub const PERSON: Ctx = Ctx {
        roots: &[Root::SelfP, Root::World, Root::Place, Root::Household],
    };
    /// Storylet context: a, b, world, settlement.
    pub const STORYLET: Ctx = Ctx {
        roots: &[Root::A, Root::B, Root::World, Root::Place],
    };
    /// World context only.
    pub const WORLD: Ctx = Ctx {
        roots: &[Root::World],
    };
}

/// Interned strings (ids, tags, words). Ids are assigned in first-seen order, which is
/// deterministic because content is compiled in sorted order.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Symbols {
    list: Vec<String>,
    index: BTreeMap<String, u32>,
}

impl Symbols {
    /// Intern a word.
    pub fn intern(&mut self, s: &str) -> u32 {
        if let Some(i) = self.index.get(s) {
            return *i;
        }
        let i = u32::try_from(self.list.len()).unwrap_or(u32::MAX - 1);
        self.list.push(s.to_owned());
        self.index.insert(s.to_owned(), i);
        i
    }

    /// Look a word up without interning.
    #[must_use]
    pub fn get(&self, s: &str) -> Option<u32> {
        self.index.get(s).copied()
    }

    /// The word for an id.
    #[must_use]
    pub fn name(&self, id: u32) -> &str {
        usize::try_from(id)
            .ok()
            .and_then(|i| self.list.get(i))
            .map_or("", String::as_str)
    }

    /// Number of symbols.
    #[must_use]
    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// No symbols yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
}

/// One bytecode instruction.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum Op {
    /// Push a number.
    Num(i64),
    /// Push a boolean.
    Bool(bool),
    /// Push a symbol.
    Sym(u32),
    /// Push a context root.
    Root(Root),
    /// Call a builtin: pops `argc` arguments, then the receiver unless global.
    Call(u16, u8),
    /// Boolean not.
    Not,
    /// Numeric negation.
    Neg,
    /// Arithmetic and comparison.
    Bin(BinOp),
    /// `and`: if the top is false skip `n` ops keeping it, else pop it.
    AndJump(u16),
    /// `or`: if the top is true skip `n` ops keeping it, else pop it.
    OrJump(u16),
    /// Comprehension over the list on top of the stack; the next `n` ops are its predicate.
    Comp(CompKind, u16, bool),
    /// Assign: pops the value, `argc` arguments, then the receiver.
    Assign(u16, u8, AssignOp),
    /// Discard the top of the stack.
    Pop,
}

/// A compiled expression or statement.
#[derive(Clone, Eq, PartialEq, Debug)]
pub struct Program {
    /// Instructions.
    pub ops: Vec<Op>,
    /// Result type.
    pub kind: Kind,
}

struct Cx<'a> {
    ctx: Ctx,
    syms: &'a mut Symbols,
    ops: Vec<Op>,
    in_where: bool,
}

fn int(n: usize) -> u16 {
    u16::try_from(n).unwrap_or(u16::MAX)
}

impl Cx<'_> {
    fn expr(&mut self, ast: &Ast, pos: usize) -> Result<Kind, ExprError> {
        match ast {
            Ast::Num(n) => {
                self.ops.push(Op::Num(*n));
                Ok(Kind::Num)
            }
            Ast::Bool(b) => {
                self.ops.push(Op::Bool(*b));
                Ok(Kind::Bool)
            }
            Ast::Str(s) => {
                let id = self.syms.intern(s);
                self.ops.push(Op::Sym(id));
                Ok(Kind::Sym)
            }
            Ast::Root(name) => {
                let root = Root::from_name(name)
                    .ok_or_else(|| ExprError::new(pos, format!("unknown name \"{name}\"")))?;
                let allowed = self.ctx.roots.contains(&root) || (root == Root::It && self.in_where);
                if !allowed {
                    return Err(ExprError::new(
                        pos,
                        format!("\"{name}\" is not available here"),
                    ));
                }
                self.ops.push(Op::Root(root));
                Ok(root.kind())
            }
            Ast::Not(e) => {
                self.want(e, pos, Kind::Bool)?;
                self.ops.push(Op::Not);
                Ok(Kind::Bool)
            }
            Ast::Neg(e) => {
                self.want(e, pos, Kind::Num)?;
                self.ops.push(Op::Neg);
                Ok(Kind::Num)
            }
            Ast::Bin(op, l, r) => self.binary(*op, l, r, pos),
            Ast::Global { name, args } => {
                let (id, b) = find_builtin(Kind::Global, name)
                    .ok_or_else(|| ExprError::new(pos, format!("unknown function \"{name}\"")))?;
                self.call_args(b.args, args, pos, name)?;
                self.ops
                    .push(Op::Call(id, u8::try_from(args.len()).unwrap_or(0)));
                Ok(b.ret)
            }
            Ast::Member { recv, name, args } => {
                let rk = self.expr(recv, pos)?;
                let (id, b) = find_builtin(rk, name).ok_or_else(|| {
                    ExprError::new(pos, format!("a {} has no member \"{name}\"", rk.name()))
                })?;
                self.call_args(b.args, args, pos, name)?;
                self.ops
                    .push(Op::Call(id, u8::try_from(args.len()).unwrap_or(0)));
                Ok(b.ret)
            }
            Ast::Comp { kind, list, pred } => {
                let lk = self.expr(list, pos)?;
                if lk != Kind::PersonList {
                    return Err(ExprError::new(
                        pos,
                        format!("expected a list of persons, found a {}", lk.name()),
                    ));
                }
                if self.in_where {
                    return Err(ExprError::new(pos, "comprehensions cannot be nested"));
                }
                let at = self.ops.len();
                self.ops.push(Op::Pop); // placeholder
                let start = self.ops.len();
                if let Some(p) = pred {
                    self.in_where = true;
                    let k = self.expr(p, pos);
                    self.in_where = false;
                    if k? != Kind::Bool {
                        return Err(ExprError::new(
                            pos,
                            "the condition after `where` must be true or false",
                        ));
                    }
                }
                let len = int(self.ops.len() - start);
                self.ops[at] = Op::Comp(*kind, len, pred.is_some());
                Ok(if *kind == CompKind::Count {
                    Kind::Num
                } else {
                    Kind::Bool
                })
            }
        }
    }

    fn want(&mut self, ast: &Ast, pos: usize, k: Kind) -> Result<(), ExprError> {
        let got = self.expr(ast, pos)?;
        if got == k {
            Ok(())
        } else {
            Err(ExprError::new(
                pos,
                format!("expected {}, found {}", k.name(), got.name()),
            ))
        }
    }

    fn call_args(
        &mut self,
        want: &[Kind],
        args: &[Ast],
        pos: usize,
        name: &str,
    ) -> Result<(), ExprError> {
        if want.len() != args.len() {
            return Err(ExprError::new(
                pos,
                format!(
                    "\"{name}\" takes {} argument(s), found {}",
                    want.len(),
                    args.len()
                ),
            ));
        }
        for (a, k) in args.iter().zip(want) {
            self.want(a, pos, *k)?;
        }
        Ok(())
    }

    fn binary(&mut self, op: BinOp, l: &Ast, r: &Ast, pos: usize) -> Result<Kind, ExprError> {
        match op {
            BinOp::And | BinOp::Or => {
                self.want(l, pos, Kind::Bool)?;
                let at = self.ops.len();
                self.ops.push(Op::Pop);
                self.want(r, pos, Kind::Bool)?;
                let skip = int(self.ops.len() - at - 1);
                self.ops[at] = if op == BinOp::And {
                    Op::AndJump(skip)
                } else {
                    Op::OrJump(skip)
                };
                Ok(Kind::Bool)
            }
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div => {
                self.want(l, pos, Kind::Num)?;
                self.want(r, pos, Kind::Num)?;
                self.ops.push(Op::Bin(op));
                Ok(Kind::Num)
            }
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                self.want(l, pos, Kind::Num)?;
                self.want(r, pos, Kind::Num)?;
                self.ops.push(Op::Bin(op));
                Ok(Kind::Bool)
            }
            BinOp::Eq | BinOp::Ne => {
                let lk = self.expr(l, pos)?;
                let rk = self.expr(r, pos)?;
                if lk != rk || !matches!(lk, Kind::Num | Kind::Bool | Kind::Sym | Kind::Person) {
                    return Err(ExprError::new(
                        pos,
                        format!("cannot compare {} with {}", lk.name(), rk.name()),
                    ));
                }
                self.ops.push(Op::Bin(op));
                Ok(Kind::Bool)
            }
        }
    }
}

/// Compile an expression that must produce `expect`. A numeric expression may also be given
/// where a boolean is wanted only by writing a comparison.
pub fn compile_expr(
    src: &str,
    ctx: Ctx,
    syms: &mut Symbols,
    expect: Kind,
) -> Result<Program, ExprError> {
    if src.len() > crate::MAX_SOURCE {
        return Err(ExprError::new(0, "expression is too long"));
    }
    let parsed = parse_expr(src)?;
    let mut cx = Cx {
        ctx,
        syms,
        ops: Vec::new(),
        in_where: false,
    };
    let kind = cx.expr(&parsed.ast, parsed.pos)?;
    if kind != expect {
        return Err(ExprError::new(
            parsed.pos,
            format!("expected {}, found {}", expect.name(), kind.name()),
        ));
    }
    Ok(Program { ops: cx.ops, kind })
}

/// Compile an effect statement (`self.money += 50`, `self.add_tag('sick', 30)`).
pub fn compile_effect(src: &str, ctx: Ctx, syms: &mut Symbols) -> Result<Program, ExprError> {
    if src.len() > crate::MAX_SOURCE {
        return Err(ExprError::new(0, "statement is too long"));
    }
    let (pos, stmt) = parse_stmt(src)?;
    let mut cx = Cx {
        ctx,
        syms,
        ops: Vec::new(),
        in_where: false,
    };
    match stmt {
        Stmt::Call(ast) => {
            let k = cx.expr(&ast, pos)?;
            if !matches!(ast, Ast::Member { .. } | Ast::Global { .. }) {
                return Err(ExprError::new(
                    pos,
                    "an effect must be a call or an assignment",
                ));
            }
            if k != Kind::Void {
                return Err(ExprError::new(
                    pos,
                    "an effect must change something; this expression only reads a value",
                ));
            }
        }
        Stmt::Assign { lhs, op, rhs } => {
            let Ast::Member { recv, name, args } = &lhs else {
                return Err(ExprError::new(
                    pos,
                    "the left side of an assignment must be a member like self.money",
                ));
            };
            let rk = cx.expr(recv, pos)?;
            let (id, b) = find_builtin(rk, name).ok_or_else(|| {
                ExprError::new(pos, format!("a {} has no member \"{name}\"", rk.name()))
            })?;
            if !b.settable {
                return Err(ExprError::new(
                    pos,
                    format!("\"{name}\" cannot be assigned to"),
                ));
            }
            cx.call_args(b.args, args, pos, name)?;
            cx.want(&rhs, pos, b.ret)?;
            cx.ops
                .push(Op::Assign(id, u8::try_from(args.len()).unwrap_or(0), op));
        }
    }
    Ok(Program {
        ops: cx.ops,
        kind: Kind::Void,
    })
}
