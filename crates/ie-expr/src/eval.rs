//! The bytecode interpreter.

use ie_types::{HouseholdId, LocationId, PersonId};
use serde::{Deserialize, Serialize};

use crate::builtins::{BUILTINS, Builtin, Kind};
use crate::compile::{Op, Program, Root};
use crate::parse::{BinOp, CompKind};
use crate::{DEFAULT_BUDGET, ONE};

/// How an assignment combines with the old value.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub enum AssignOp {
    /// `=`
    Set,
    /// `+=`
    Add,
    /// `-=`
    Sub,
}

/// A reference to a list the environment can materialize.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct ListRef {
    /// Which list (environment-defined).
    pub kind: u8,
    /// Owner id.
    pub id: u64,
}

/// A runtime value. `Null` is "nobody / nothing": it reads as false, zero or no symbol.
#[derive(Copy, Clone, PartialEq, Debug)]
pub enum Value {
    /// Nothing.
    Null,
    /// Boolean.
    Bool(bool),
    /// Fixed-point number, scaled by 1000.
    Num(i64),
    /// Interned word.
    Sym(u32),
    /// A person.
    Person(PersonId),
    /// A relationship `a -> b`.
    Rel(PersonId, PersonId),
    /// A household.
    Household(HouseholdId),
    /// A place.
    Place(LocationId),
    /// The world.
    World,
    /// A list of persons.
    List(ListRef),
}

impl Value {
    fn truthy(self) -> bool {
        matches!(self, Value::Bool(true))
    }

    fn num(self) -> i64 {
        match self {
            Value::Num(n) => n,
            Value::Bool(b) => i64::from(b) * ONE,
            _ => 0,
        }
    }
}

/// What the simulation provides to the interpreter.
pub trait Env {
    /// Value of a context root.
    fn root(&mut self, r: Root) -> Value;
    /// Bind `it` for the next predicate run.
    fn set_it(&mut self, p: PersonId);
    /// Call a builtin member. `recv` is `Null` for global functions.
    fn call(&mut self, id: u16, b: &Builtin, recv: Value, args: &[Value]) -> Value;
    /// Assign through a settable member.
    fn assign(
        &mut self,
        id: u16,
        b: &Builtin,
        recv: Value,
        args: &[Value],
        op: AssignOp,
        value: i64,
    );
    /// The persons in a list.
    fn list(&mut self, l: ListRef) -> Vec<PersonId>;
}

/// Counters from one evaluation.
#[derive(Copy, Clone, Default, Debug)]
pub struct EvalStats {
    /// Comprehension elements visited.
    pub iterations: u32,
    /// The iteration budget ran out; the result is `false` / `0`.
    pub over_budget: bool,
}

struct Vm<'a, E: Env> {
    env: &'a mut E,
    stack: Vec<Value>,
    stats: EvalStats,
    budget: u32,
}

fn arith(op: BinOp, a: i64, b: i64) -> i64 {
    match op {
        BinOp::Add => a.saturating_add(b),
        BinOp::Sub => a.saturating_sub(b),
        BinOp::Mul => i64::try_from(i128::from(a) * i128::from(b) / i128::from(ONE)).unwrap_or(
            if (a < 0) == (b < 0) {
                i64::MAX
            } else {
                i64::MIN
            },
        ),
        BinOp::Div => {
            if b == 0 {
                0
            } else {
                i64::try_from(i128::from(a) * i128::from(ONE) / i128::from(b)).unwrap_or(0)
            }
        }
        _ => 0,
    }
}

impl<E: Env> Vm<'_, E> {
    fn pop(&mut self) -> Value {
        self.stack.pop().unwrap_or(Value::Null)
    }

    fn exec(&mut self, ops: &[Op]) {
        let mut i = 0;
        while i < ops.len() {
            match ops[i] {
                Op::Num(n) => self.stack.push(Value::Num(n)),
                Op::Bool(b) => self.stack.push(Value::Bool(b)),
                Op::Sym(s) => self.stack.push(Value::Sym(s)),
                Op::Root(r) => {
                    let v = self.env.root(r);
                    self.stack.push(v);
                }
                Op::Call(id, argc) => {
                    let n = usize::from(argc);
                    let at = self.stack.len().saturating_sub(n);
                    let args: Vec<Value> = self.stack.split_off(at);
                    let b = &BUILTINS[usize::from(id).min(BUILTINS.len() - 1)];
                    let recv = if b.recv == Kind::Global {
                        Value::Null
                    } else {
                        self.pop()
                    };
                    let v = self.env.call(id, b, recv, &args);
                    self.stack.push(v);
                }
                Op::Not => {
                    let v = self.pop();
                    self.stack.push(Value::Bool(!v.truthy()));
                }
                Op::Neg => {
                    let v = self.pop();
                    self.stack.push(Value::Num(v.num().saturating_neg()));
                }
                Op::Bin(op) => {
                    let r = self.pop();
                    let l = self.pop();
                    let v = match op {
                        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div => {
                            Value::Num(arith(op, l.num(), r.num()))
                        }
                        BinOp::Lt => Value::Bool(l.num() < r.num()),
                        BinOp::Le => Value::Bool(l.num() <= r.num()),
                        BinOp::Gt => Value::Bool(l.num() > r.num()),
                        BinOp::Ge => Value::Bool(l.num() >= r.num()),
                        BinOp::Eq => Value::Bool(l == r),
                        BinOp::Ne => Value::Bool(l != r),
                        BinOp::And | BinOp::Or => Value::Null,
                    };
                    self.stack.push(v);
                }
                Op::AndJump(n) => {
                    if self.stack.last().copied().is_some_and(Value::truthy) {
                        self.stack.pop();
                    } else {
                        i += usize::from(n);
                    }
                }
                Op::OrJump(n) => {
                    if self.stack.last().copied().is_some_and(Value::truthy) {
                        i += usize::from(n);
                    } else {
                        self.stack.pop();
                    }
                }
                Op::Comp(kind, len, has_pred) => {
                    let len = usize::from(len);
                    let pred = &ops[i + 1..(i + 1 + len).min(ops.len())];
                    let list = match self.pop() {
                        Value::List(l) => self.env.list(l),
                        _ => Vec::new(),
                    };
                    let mut count: i64 = 0;
                    let mut all = true;
                    for p in list {
                        self.stats.iterations += 1;
                        if self.stats.iterations > self.budget {
                            self.stats.over_budget = true;
                            count = 0;
                            all = false;
                            break;
                        }
                        let keep = if has_pred {
                            self.env.set_it(p);
                            self.exec(pred);
                            self.pop().truthy()
                        } else {
                            true
                        };
                        if keep {
                            count += 1;
                        } else {
                            all = false;
                        }
                        if kind == CompKind::Any && count > 0 {
                            break;
                        }
                    }
                    self.stack.push(match kind {
                        CompKind::Count => Value::Num(count * ONE),
                        CompKind::Any => Value::Bool(count > 0),
                        CompKind::All => Value::Bool(all),
                    });
                    i += len;
                }
                Op::Assign(id, argc, op) => {
                    let value = self.pop().num();
                    let n = usize::from(argc);
                    let at = self.stack.len().saturating_sub(n);
                    let args: Vec<Value> = self.stack.split_off(at);
                    let recv = self.pop();
                    let b = &BUILTINS[usize::from(id).min(BUILTINS.len() - 1)];
                    self.env.assign(id, b, recv, &args, op, value);
                }
                Op::Pop => {
                    self.pop();
                }
            }
            i += 1;
        }
    }
}

/// Run a program. Returns the result (`Null` for statements) and counters.
pub fn run<E: Env>(prog: &Program, env: &mut E) -> (Value, EvalStats) {
    let mut vm = Vm {
        env,
        stack: Vec::with_capacity(16),
        stats: EvalStats::default(),
        budget: DEFAULT_BUDGET,
    };
    vm.exec(&prog.ops);
    let v = if vm.stats.over_budget {
        Value::Null
    } else {
        vm.stack.pop().unwrap_or(Value::Null)
    };
    (v, vm.stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compile::{Ctx, Symbols, compile_effect, compile_expr};
    use proptest::prelude::*;

    /// A tiny world: person 1 is 20 years old, has 3 children aged 1, 2, 3.
    struct Mock {
        money: i64,
        it: PersonId,
        tags: Vec<u32>,
        syms: Symbols,
    }

    impl Env for Mock {
        fn root(&mut self, r: Root) -> Value {
            match r {
                Root::SelfP => Value::Person(PersonId(1)),
                Root::It => Value::Person(self.it),
                Root::World => Value::World,
                _ => Value::Null,
            }
        }
        fn set_it(&mut self, p: PersonId) {
            self.it = p;
        }
        fn call(&mut self, _id: u16, b: &Builtin, recv: Value, args: &[Value]) -> Value {
            match (b.name, recv) {
                ("age", Value::Person(p)) => {
                    Value::Num(if p.0 == 1 { 20 * ONE } else { p.0 as i64 * ONE })
                }
                ("money", _) => Value::Num(self.money),
                ("children", _) => Value::List(ListRef { kind: 0, id: 1 }),
                ("stage", _) => Value::Sym(self.syms.get("adult").unwrap_or(u32::MAX)),
                ("has_tag", _) => {
                    Value::Bool(matches!(args[0], Value::Sym(s) if self.tags.contains(&s)))
                }
                ("years", _) | ("days", _) => args[0],
                _ => Value::Null,
            }
        }
        fn assign(
            &mut self,
            _id: u16,
            _b: &Builtin,
            _recv: Value,
            _args: &[Value],
            op: AssignOp,
            value: i64,
        ) {
            match op {
                AssignOp::Set => self.money = value,
                AssignOp::Add => self.money += value,
                AssignOp::Sub => self.money -= value,
            }
        }
        fn list(&mut self, _l: ListRef) -> Vec<PersonId> {
            vec![PersonId(2), PersonId(3), PersonId(4)]
        }
    }

    fn eval(src: &str) -> Value {
        let mut syms = Symbols::default();
        syms.intern("adult");
        let prog = compile_expr(
            src,
            Ctx::PERSON,
            &mut syms,
            if src.contains('<')
                || src.contains('>')
                || src.contains("==")
                || src.contains("and")
                || src.contains("count(") && false
            {
                Kind::Bool
            } else {
                Kind::Num
            },
        )
        .unwrap();
        let mut env = Mock {
            money: 100 * ONE,
            it: PersonId(0),
            tags: vec![],
            syms,
        };
        run(&prog, &mut env).0
    }

    #[test]
    fn arithmetic_is_fixed_point() {
        assert_eq!(eval("1.5 * 2 + 0.25"), Value::Num(3250));
        assert_eq!(eval("10 / 4"), Value::Num(2500));
        assert_eq!(eval("1 / 0"), Value::Num(0));
        assert_eq!(eval("-self.age + 5"), Value::Num(-15_000));
    }

    #[test]
    fn comparisons_and_short_circuit() {
        assert_eq!(
            eval("self.age >= years(16) and self.stage == 'adult'"),
            Value::Bool(true)
        );
        assert_eq!(eval("self.age < 16 or self.money > 50"), Value::Bool(true));
        assert_eq!(eval("false and self.money > 50"), Value::Bool(false));
        assert_eq!(eval("not (self.age < 16)"), Value::Bool(true));
    }

    #[test]
    fn comprehensions_count_and_filter() {
        let mut syms = Symbols::default();
        let p = compile_expr(
            "count(self.children where it.age >= 3)",
            Ctx::PERSON,
            &mut syms,
            Kind::Num,
        )
        .unwrap();
        let mut env = Mock {
            money: 0,
            it: PersonId(0),
            tags: vec![],
            syms,
        };
        assert_eq!(run(&p, &mut env).0, Value::Num(2000));
    }

    #[test]
    fn effects_assign() {
        let mut syms = Symbols::default();
        let p = compile_effect("self.money += 50", Ctx::PERSON, &mut syms).unwrap();
        let mut env = Mock {
            money: 100 * ONE,
            it: PersonId(0),
            tags: vec![],
            syms,
        };
        run(&p, &mut env);
        assert_eq!(env.money, 150 * ONE);
    }

    #[test]
    fn type_errors_are_reported_with_positions() {
        let mut s = Symbols::default();
        for bad in [
            "self.nope",
            "self.age + 'x'",
            "self.age >= ",
            "world.age",
            "count(self.age)",
            "it.age",
            "self.money = 5",
            "((((",
        ] {
            assert!(
                compile_expr(bad, Ctx::PERSON, &mut s, Kind::Bool).is_err(),
                "{bad}"
            );
        }
        assert!(
            compile_effect("self.age += 1", Ctx::PERSON, &mut s).is_err(),
            "age is read only"
        );
        assert!(compile_effect("self.money", Ctx::PERSON, &mut s).is_err());
    }

    #[test]
    fn budget_stops_runaway_comprehensions() {
        struct Big;
        impl Env for Big {
            fn root(&mut self, _: Root) -> Value {
                Value::List(ListRef { kind: 0, id: 0 })
            }
            fn set_it(&mut self, _: PersonId) {}
            fn call(&mut self, _: u16, _: &Builtin, _: Value, _: &[Value]) -> Value {
                Value::List(ListRef { kind: 0, id: 0 })
            }
            fn assign(&mut self, _: u16, _: &Builtin, _: Value, _: &[Value], _: AssignOp, _: i64) {}
            fn list(&mut self, _: ListRef) -> Vec<PersonId> {
                (0..50_000).map(PersonId).collect()
            }
        }
        let mut s = Symbols::default();
        let p = compile_expr("count(world.persons)", Ctx::WORLD, &mut s, Kind::Num).unwrap();
        let (v, stats) = run(&p, &mut Big);
        assert!(stats.over_budget);
        assert_eq!(v, Value::Null);
    }

    proptest! {
        #[test]
        fn arbitrary_text_never_panics(src in ".{0,200}") {
            let mut s = Symbols::default();
            let _ = compile_expr(&src, Ctx::PERSON, &mut s, Kind::Bool);
            let _ = compile_effect(&src, Ctx::PERSON, &mut s);
        }

        #[test]
        fn deep_nesting_is_rejected_not_overflowed(depth in 0usize..400) {
            let src = format!("{}1{}", "(".repeat(depth), ")".repeat(depth));
            let mut s = Symbols::default();
            let r = compile_expr(&src, Ctx::PERSON, &mut s, Kind::Num);
            prop_assert_eq!(r.is_ok(), depth < 32);
        }
    }
}
