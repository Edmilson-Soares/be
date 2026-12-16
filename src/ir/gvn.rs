//! GVN (global value numbering) over SSA, by dominance.
//!
//! Walks the dominator tree with a scoped table of expressions: an
//! expression is only replaced by an equivalent definition that **dominates** its use
//! (in the same block or in a dominating block), so nothing is moved and no path
//! starts executing an instruction it did not execute before.
//!
//! What is numbered (pure, determined only by the operands): `add/sub/mul/div/rem`,
//! `cmp`, `neg`, `not`, `cast` and `phi` of the same block with equal incoming entries.
//! Never numbered: `call` (effects, including externals), `load`/`store` (memory).
//!
//! `div/rem`: the lowering places the guards (zero, MIN/-1) before each division. A
//! division is only replaced by another that dominates it; that one executed first, with the
//! same guards satisfied, and had it trapped the program would not have got here.
//! Divisions in sibling branches (no dominance) are never unified.
//!
//! Out of scope (phases of their own): constant propagation across blocks / `phi` (SCCP),
//! jumps on already known conditions, hoisting, PRE.

use super::cfg::Cfg;
use super::*;
use std::collections::HashMap;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct GvnStats {
    /// Replacements by a definition in the same block.
    pub local: usize,
    /// Replacements by a definition in a dominating block.
    pub global: usize,
    /// `phi` of the same block with identical incoming entries.
    pub phis_merged: usize,
    /// `phi` that became trivial after the replacements.
    pub trivial_phis: usize,
}

impl GvnStats {
    pub fn total(&self) -> usize {
        self.local + self.global + self.phis_merged + self.trivial_phis
    }
    fn add(&mut self, o: &GvnStats) {
        self.local += o.local;
        self.global += o.global;
        self.phis_merged += o.phis_merged;
        self.trivial_phis += o.trivial_phis;
    }
}

/// Scope of the expression table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Table cleared at each block: only redundancies within the same block.
    Local,
    /// Table inherited along the dominator tree.
    Global,
}

type Vk = (u8, i64, u8);

fn ty_code(t: Ty) -> u8 {
    t as u8
}

fn vk(v: Value) -> Vk {
    match v {
        Value::Temp(t) => (0, t as i64, 0),
        Value::Param(p) => (1, p as i64, 0),
        Value::ConstInt(n, ty) => (2, n, ty_code(ty)),
        Value::ConstBool(b) => (3, b as i64, 0),
        Value::Str(i) => (4, i as i64, 0),
        Value::Undef(ty) => (5, 0, ty_code(ty)),
        Value::Unit => (6, 0, 0),
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum Key {
    Bin(u8, u8, Vk, Vk),
    Cmp(u8, u8, Vk, Vk),
    Neg(u8, Vk),
    Not(Vk),
    Cast(u8, u8, Vk),
    Phi(BlockId, u8, Vec<(BlockId, Vk)>),
}

fn sorted(a: Vk, b: Vk) -> (Vk, Vk) {
    if a <= b { (a, b) } else { (b, a) }
}

fn key_of(inst: &Inst, block: BlockId) -> Option<Key> {
    Some(match inst {
        Inst::Bin { op, ty, lhs, rhs, .. } => {
            let (a, b) = (vk(*lhs), vk(*rhs));
            let (a, b) = if matches!(op, BinKind::Add | BinKind::Mul) { sorted(a, b) } else { (a, b) };
            Key::Bin(*op as u8, ty_code(*ty), a, b)
        }
        Inst::Cmp { op, ty, lhs, rhs, .. } => {
            let (a, b) = (vk(*lhs), vk(*rhs));
            // canonical form: `a > b` == `b < a`, `a >= b` == `b <= a`, eq/ne commutative
            let (op, a, b) = match op {
                CmpKind::Gt => (CmpKind::Lt, b, a),
                CmpKind::Ge => (CmpKind::Le, b, a),
                CmpKind::Eq | CmpKind::Ne => {
                    let (x, y) = sorted(a, b);
                    (*op, x, y)
                }
                o => (*o, a, b),
            };
            Key::Cmp(op as u8, ty_code(*ty), a, b)
        }
        Inst::Neg { ty, val, .. } => Key::Neg(ty_code(*ty), vk(*val)),
        Inst::Not { val, .. } => Key::Not(vk(*val)),
        Inst::Cast { from, to, val, .. } => Key::Cast(ty_code(*from), ty_code(*to), vk(*val)),
        Inst::Phi { ty, incoming, .. } => {
            let mut inc: Vec<(BlockId, Vk)> = incoming.iter().map(|(p, v)| (*p, vk(*v))).collect();
            inc.sort();
            Key::Phi(block, ty_code(*ty), inc)
        }
        Inst::Load { .. } | Inst::Store { .. } | Inst::Call { .. } => return None,
    })
}

/// GVN in all functions; returns the counts.
pub fn gvn(m: &mut Module, scope: Scope) -> GvnStats {
    let mut total = GvnStats::default();
    for f in m.funcs.iter_mut().filter(|f| !f.external) {
        total.add(&gvn_func(f, scope));
    }
    total
}

pub fn gvn_func(f: &mut Func, scope: Scope) -> GvnStats {
    let mut total = GvnStats::default();
    // the replacement can make `phi` trivial and open new equivalences: repeat
    for _ in 0..8 {
        let mut st = one_round(f, scope);
        st.trivial_phis = super::ssa::simplify_trivial_phis(f);
        let done = st.total() == 0;
        total.add(&st);
        if done {
            break;
        }
    }
    total
}

fn one_round(f: &mut Func, scope: Scope) -> GvnStats {
    let mut st = GvnStats::default();
    let cfg = Cfg::build(f);
    if cfg.reachable.iter().any(|r| !r) {
        return st; // requires the invariant "all blocks reachable"
    }
    enum Step {
        Enter(BlockId),
        Exit(Vec<Key>),
    }
    let mut repl: HashMap<TempId, Value> = HashMap::new();
    let mut table: HashMap<Key, (TempId, BlockId)> = HashMap::new();
    let mut stack = vec![Step::Enter(0)];
    while let Some(step) = stack.pop() {
        let b = match step {
            Step::Exit(keys) => {
                for k in keys {
                    table.remove(&k);
                }
                continue;
            }
            Step::Enter(b) => b,
        };
        if scope == Scope::Local {
            table.clear();
        }
        let mut log = Vec::new();
        let old = std::mem::take(&mut f.blocks[b].insts);
        let mut new = Vec::with_capacity(old.len());
        for mut inst in old {
            map_inst_operands(&mut inst, |v| resolve(&repl, v));
            if let (Some(key), Some(dst)) = (key_of(&inst, b), inst.dst()) {
                if let Some(&(t, db)) = table.get(&key) {
                    repl.insert(dst, Value::Temp(t));
                    if matches!(inst, Inst::Phi { .. }) {
                        st.phis_merged += 1;
                    } else if db == b {
                        st.local += 1;
                    } else {
                        st.global += 1;
                    }
                    continue;
                }
                table.insert(key.clone(), (dst, b));
                log.push(key);
            }
            new.push(inst);
        }
        f.blocks[b].insts = new;
        if let Some(t) = &mut f.blocks[b].term {
            map_term_operands(t, |v| resolve(&repl, v));
        }
        stack.push(Step::Exit(log));
        for &c in cfg.children[b].iter().rev() {
            stack.push(Step::Enter(c));
        }
    }
    // uses in already visited blocks (phi entries through back edges)
    for b in &mut f.blocks {
        for i in &mut b.insts {
            map_inst_operands(i, |v| resolve(&repl, v));
        }
        if let Some(t) = &mut b.term {
            map_term_operands(t, |v| resolve(&repl, v));
        }
    }
    st
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bin(op: BinKind, ty: Ty) -> Inst {
        Inst::Bin { dst: 9, op, ty, lhs: Value::Temp(1), rhs: Value::Temp(2) }
    }

    #[test]
    fn keys_distinguish_operation_and_types() {
        let k = |i: &Inst| key_of(i, 0).unwrap();
        // same operation and operands, different types
        assert!(k(&bin(BinKind::Add, Ty::I32)) != k(&bin(BinKind::Add, Ty::I64)));
        // different operations with the same operands
        assert!(k(&bin(BinKind::Div, Ty::I32)) != k(&bin(BinKind::Rem, Ty::I32)));
        assert!(k(&bin(BinKind::Sub, Ty::I32)) != k(&bin(BinKind::Add, Ty::I32)));
        // division and remainder are not commutative
        let swapped = Inst::Bin { dst: 9, op: BinKind::Div, ty: Ty::I32, lhs: Value::Temp(2), rhs: Value::Temp(1) };
        assert!(k(&bin(BinKind::Div, Ty::I32)) != k(&swapped));
        // casts: direction and types matter
        let c = |from, to| Inst::Cast { dst: 9, from, to, val: Value::Temp(1) };
        assert!(k(&c(Ty::I32, Ty::I64)) != k(&c(Ty::I64, Ty::I32)));
        // constants with the same value and different types
        let n = |ty| Inst::Neg { dst: 9, ty, val: Value::ConstInt(5, ty) };
        assert!(k(&n(Ty::I32)) != k(&n(Ty::I64)));
        // comparisons: `<` and `<=` distinct, `>` == `<` with operands swapped
        let cmp = |op, l, r| Inst::Cmp { dst: 9, op, ty: Ty::I32, lhs: Value::Temp(l), rhs: Value::Temp(r) };
        assert!(k(&cmp(CmpKind::Lt, 1, 2)) != k(&cmp(CmpKind::Le, 1, 2)));
        assert!(k(&cmp(CmpKind::Gt, 1, 2)) == k(&cmp(CmpKind::Lt, 2, 1)));
        assert!(k(&cmp(CmpKind::Lt, 1, 2)) != k(&cmp(CmpKind::Lt, 2, 1)));
        // calls and memory never have a key
        assert!(key_of(&Inst::Load { dst: 9, slot: 0 }, 0).is_none());
        assert!(key_of(&Inst::Call { dst: Some(9), callee: 0, name: "f".into(), args: vec![] }, 0).is_none());
    }
}
