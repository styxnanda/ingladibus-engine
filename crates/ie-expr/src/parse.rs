//! Lexer and parser. Hand written recursive descent with hard limits, so hostile input cannot
//! overflow the stack or allocate without bound.

use crate::compile::ExprError;
use crate::eval::AssignOp;

const MAX_DEPTH: u32 = 32;
const MAX_NODES: u32 = 512;

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum CompKind {
    Count,
    Any,
    All,
}

#[derive(Clone, Debug)]
pub(crate) enum Ast {
    Num(i64),
    Bool(bool),
    Str(String),
    Root(String),
    /// `recv.name` or `recv.name(args)`.
    Member {
        recv: Box<Ast>,
        name: String,
        args: Vec<Ast>,
    },
    /// `name(args)` for a global function.
    Global {
        name: String,
        args: Vec<Ast>,
    },
    Not(Box<Ast>),
    Neg(Box<Ast>),
    Bin(BinOp, Box<Ast>, Box<Ast>),
    Comp {
        kind: CompKind,
        list: Box<Ast>,
        pred: Option<Box<Ast>>,
    },
}

#[derive(Clone, Debug)]
pub(crate) struct Spanned {
    pub pos: usize,
    pub ast: Ast,
}

#[derive(Clone, PartialEq, Debug)]
enum Tok {
    Num(i64),
    Str(String),
    Ident(String),
    Punct(&'static str),
    End,
}

fn lex(src: &str) -> Result<Vec<(usize, Tok)>, ExprError> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() {
            let start = i;
            let mut whole: i64 = 0;
            while i < b.len() && b[i].is_ascii_digit() {
                whole = whole
                    .checked_mul(10)
                    .and_then(|w| w.checked_add(i64::from(b[i] - b'0')))
                    .filter(|w| *w < 1_000_000_000_000)
                    .ok_or_else(|| ExprError::new(start, "number too large"))?;
                i += 1;
            }
            let mut frac: i64 = 0;
            if i + 1 < b.len() && b[i] == b'.' && b[i + 1].is_ascii_digit() {
                i += 1;
                let mut scale = 100;
                while i < b.len() && b[i].is_ascii_digit() {
                    if scale > 0 {
                        frac += i64::from(b[i] - b'0') * scale;
                        scale /= 10;
                    }
                    i += 1;
                }
            }
            out.push((start, Tok::Num(whole * 1000 + frac)));
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let start = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            out.push((start, Tok::Ident(src[start..i].to_owned())));
        } else if c == b'\'' || c == b'"' {
            let start = i;
            i += 1;
            let s0 = i;
            while i < b.len() && b[i] != c {
                i += 1;
            }
            if i >= b.len() {
                return Err(ExprError::new(start, "unterminated string"));
            }
            out.push((start, Tok::Str(src[s0..i].to_owned())));
            i += 1;
        } else {
            let two = src.get(i..i + 2).unwrap_or("");
            let p: &'static str = match two {
                "==" => "==",
                "!=" => "!=",
                "<=" => "<=",
                ">=" => ">=",
                "+=" => "+=",
                "-=" => "-=",
                _ => match c {
                    b'(' => "(",
                    b')' => ")",
                    b',' => ",",
                    b'.' => ".",
                    b'+' => "+",
                    b'-' => "-",
                    b'*' => "*",
                    b'/' => "/",
                    b'<' => "<",
                    b'>' => ">",
                    b'=' => "=",
                    _ => {
                        return Err(ExprError::new(
                            i,
                            format!(
                                "unexpected character '{}'",
                                src[i..].chars().next().unwrap_or('?')
                            ),
                        ));
                    }
                },
            };
            out.push((i, Tok::Punct(p)));
            i += p.len();
        }
    }
    out.push((src.len(), Tok::End));
    Ok(out)
}

struct Parser {
    toks: Vec<(usize, Tok)>,
    at: usize,
    depth: u32,
    nodes: u32,
}

impl Parser {
    fn peek(&self) -> &Tok {
        &self.toks[self.at].1
    }

    fn pos(&self) -> usize {
        self.toks[self.at].0
    }

    fn bump(&mut self) -> Tok {
        let t = self.toks[self.at].1.clone();
        if self.at + 1 < self.toks.len() {
            self.at += 1;
        }
        t
    }

    fn eat(&mut self, p: &str) -> bool {
        if matches!(self.peek(), Tok::Punct(q) if *q == p) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn eat_word(&mut self, w: &str) -> bool {
        if matches!(self.peek(), Tok::Ident(q) if q == w) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, p: &str) -> Result<(), ExprError> {
        if self.eat(p) {
            Ok(())
        } else {
            Err(ExprError::new(self.pos(), format!("expected '{p}'")))
        }
    }

    fn node(&mut self, pos: usize, ast: Ast) -> Result<Spanned, ExprError> {
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            return Err(ExprError::new(pos, "expression is too large"));
        }
        Ok(Spanned { pos, ast })
    }

    fn enter(&mut self) -> Result<(), ExprError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            Err(ExprError::new(
                self.pos(),
                "expression is nested too deeply",
            ))
        } else {
            Ok(())
        }
    }

    fn expr(&mut self) -> Result<Spanned, ExprError> {
        self.enter()?;
        let r = self.or();
        self.depth -= 1;
        r
    }

    fn bin_level(
        &mut self,
        next: fn(&mut Self) -> Result<Spanned, ExprError>,
        ops: &[(&str, BinOp)],
        words: bool,
    ) -> Result<Spanned, ExprError> {
        let mut lhs = next(self)?;
        loop {
            let pos = self.pos();
            let found = ops.iter().find(|(s, _)| {
                if words {
                    matches!(self.peek(), Tok::Ident(w) if w == s)
                } else {
                    matches!(self.peek(), Tok::Punct(p) if p == s)
                }
            });
            let Some((_, op)) = found else { return Ok(lhs) };
            let op = *op;
            self.bump();
            let rhs = next(self)?;
            lhs = self.node(pos, Ast::Bin(op, Box::new(lhs.ast), Box::new(rhs.ast)))?;
        }
    }

    fn or(&mut self) -> Result<Spanned, ExprError> {
        self.bin_level(Self::and, &[("or", BinOp::Or)], true)
    }

    fn and(&mut self) -> Result<Spanned, ExprError> {
        self.bin_level(Self::not, &[("and", BinOp::And)], true)
    }

    fn not(&mut self) -> Result<Spanned, ExprError> {
        let pos = self.pos();
        if self.eat_word("not") {
            self.enter()?;
            let inner = self.not();
            self.depth -= 1;
            return self.node(pos, Ast::Not(Box::new(inner?.ast)));
        }
        self.cmp()
    }

    fn cmp(&mut self) -> Result<Spanned, ExprError> {
        self.bin_level(
            Self::add,
            &[
                ("==", BinOp::Eq),
                ("!=", BinOp::Ne),
                ("<=", BinOp::Le),
                (">=", BinOp::Ge),
                ("<", BinOp::Lt),
                (">", BinOp::Gt),
            ],
            false,
        )
    }

    fn add(&mut self) -> Result<Spanned, ExprError> {
        self.bin_level(Self::mul, &[("+", BinOp::Add), ("-", BinOp::Sub)], false)
    }

    fn mul(&mut self) -> Result<Spanned, ExprError> {
        self.bin_level(Self::unary, &[("*", BinOp::Mul), ("/", BinOp::Div)], false)
    }

    fn unary(&mut self) -> Result<Spanned, ExprError> {
        let pos = self.pos();
        if self.eat("-") {
            self.enter()?;
            let inner = self.unary();
            self.depth -= 1;
            return self.node(pos, Ast::Neg(Box::new(inner?.ast)));
        }
        self.postfix()
    }

    fn args(&mut self) -> Result<Vec<Ast>, ExprError> {
        let mut args = Vec::new();
        if self.eat(")") {
            return Ok(args);
        }
        loop {
            args.push(self.expr()?.ast);
            if self.eat(")") {
                return Ok(args);
            }
            self.expect(",")?;
            if args.len() >= 8 {
                return Err(ExprError::new(self.pos(), "too many arguments"));
            }
        }
    }

    fn postfix(&mut self) -> Result<Spanned, ExprError> {
        let mut cur = self.primary()?;
        while self.eat(".") {
            let pos = self.pos();
            let Tok::Ident(name) = self.bump() else {
                return Err(ExprError::new(pos, "expected a member name after '.'"));
            };
            let args = if self.eat("(") {
                self.args()?
            } else {
                Vec::new()
            };
            cur = self.node(
                pos,
                Ast::Member {
                    recv: Box::new(cur.ast),
                    name,
                    args,
                },
            )?;
        }
        Ok(cur)
    }

    fn primary(&mut self) -> Result<Spanned, ExprError> {
        let pos = self.pos();
        match self.bump() {
            Tok::Num(n) => self.node(pos, Ast::Num(n)),
            Tok::Str(s) => self.node(pos, Ast::Str(s)),
            Tok::Punct("(") => {
                let inner = self.expr()?;
                self.expect(")")?;
                Ok(inner)
            }
            Tok::Ident(w) => match w.as_str() {
                "true" => self.node(pos, Ast::Bool(true)),
                "false" => self.node(pos, Ast::Bool(false)),
                "count" | "any" | "all" if matches!(self.peek(), Tok::Punct("(")) => {
                    self.bump();
                    let kind = match w.as_str() {
                        "count" => CompKind::Count,
                        "any" => CompKind::Any,
                        _ => CompKind::All,
                    };
                    let list = self.expr()?;
                    let pred = if self.eat_word("where") {
                        Some(Box::new(self.expr()?.ast))
                    } else {
                        None
                    };
                    self.expect(")")?;
                    self.node(
                        pos,
                        Ast::Comp {
                            kind,
                            list: Box::new(list.ast),
                            pred,
                        },
                    )
                }
                _ if matches!(self.peek(), Tok::Punct("(")) => {
                    self.bump();
                    let args = self.args()?;
                    self.node(pos, Ast::Global { name: w, args })
                }
                _ => self.node(pos, Ast::Root(w)),
            },
            Tok::Punct(p) => Err(ExprError::new(pos, format!("unexpected '{p}'"))),
            Tok::End => Err(ExprError::new(pos, "unexpected end of expression")),
        }
    }
}

fn parser(src: &str) -> Result<Parser, ExprError> {
    Ok(Parser {
        toks: lex(src)?,
        at: 0,
        depth: 0,
        nodes: 0,
    })
}

/// Parse a whole expression.
pub(crate) fn parse_expr(src: &str) -> Result<Spanned, ExprError> {
    let mut p = parser(src)?;
    let e = p.expr()?;
    if !matches!(p.peek(), Tok::End) {
        return Err(ExprError::new(
            p.pos(),
            "unexpected text after the expression",
        ));
    }
    Ok(e)
}

pub(crate) enum Stmt {
    Assign { lhs: Ast, op: AssignOp, rhs: Ast },
    Call(Ast),
}

/// Parse one effect statement: `lhs (=|+=|-=) expr` or a bare call.
pub(crate) fn parse_stmt(src: &str) -> Result<(usize, Stmt), ExprError> {
    let mut p = parser(src)?;
    let lhs = p.expr()?;
    let pos = lhs.pos;
    let op = if p.eat("+=") {
        Some(AssignOp::Add)
    } else if p.eat("-=") {
        Some(AssignOp::Sub)
    } else if p.eat("=") {
        Some(AssignOp::Set)
    } else {
        None
    };
    let stmt = match op {
        Some(op) => Stmt::Assign {
            lhs: lhs.ast,
            op,
            rhs: p.expr()?.ast,
        },
        None => Stmt::Call(lhs.ast),
    };
    if !matches!(p.peek(), Tok::End) {
        return Err(ExprError::new(
            p.pos(),
            "unexpected text after the statement",
        ));
    }
    Ok((pos, stmt))
}
