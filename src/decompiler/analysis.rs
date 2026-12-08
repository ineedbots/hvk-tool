//! Bounded CFG and register def/use analysis, matching the T6 reference algorithm.
use super::instruction::{Instruction, Op};
use crate::{
    Error, Result,
    bytecode::{Prototype, Target},
};
use std::collections::{BTreeMap, BTreeSet};

/// Keep adversarial quadratic graphs from monopolizing decompilation.
pub const MAX_WORK: usize = 32_000_000;
pub(crate) struct Work(usize);
impl Default for Work {
    fn default() -> Self {
        Self(MAX_WORK)
    }
}
impl Work {
    fn charge(&mut self, n: usize) -> Result<()> {
        self.0 = self
            .0
            .checked_sub(n)
            .ok_or_else(|| Error::new("decompiler analysis work limit exceeded"))?;
        Ok(())
    }
}

/// A basic block whose instruction bounds refer to raw code positions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// Inclusive first raw instruction position.
    pub start: usize,
    /// Exclusive raw end; embedded DATA belongs to the preceding operation.
    pub end: usize,
    /// Indices of successor basic blocks.
    pub successors: Vec<usize>,
    /// Indices of predecessor basic blocks.
    pub predecessors: Vec<usize>,
    /// Whether control flow from the function entry reaches this block.
    pub reachable: bool,
}

/// Control-flow and register-use facts for one prototype and its children.
/// Per-instruction vectors use raw positions, including embedded DATA words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    /// Diagnostic prototype path, such as `main.children[0]`.
    pub path: String,
    /// Decoded instructions at their original raw code positions.
    pub code: Vec<Instruction>,
    /// Registers read at each raw instruction position.
    pub reads: Vec<Vec<u16>>,
    /// Ordinary writes. TESTSET's edge-specific write is handled separately.
    pub writes: Vec<Vec<u16>>,
    /// Raw instruction positions; DATA entries have no execution edges.
    pub successors: Vec<Vec<usize>>,
    /// Incoming execution edges for each raw instruction position.
    pub predecessors: Vec<Vec<usize>>,
    /// Basic blocks in raw instruction order.
    pub blocks: Vec<Block>,
    /// Basic-block index for each raw position, when assigned.
    pub block_at: Vec<Option<usize>>,
    /// Whether each raw instruction position is reachable from entry.
    pub reachable: Vec<bool>,
    /// Most recent open call/vararg result base in instruction order.
    /// This mirrors the reference; it is not a general reaching-definitions fact.
    pub multret_base: Vec<Option<u16>>,
    /// Number of distinct reading instructions reached before the definition dies.
    pub uses: BTreeMap<(usize, u16), usize>,
    /// Recursive analysis of child prototypes in serialized order.
    pub children: Vec<Function>,
}

impl Function {
    /// Return reading-instruction count for the definition at `(pc, register)`.
    /// Returns zero when that definition has no recorded uses.
    pub fn use_count(&self, pc: usize, register: u16) -> usize {
        self.uses.get(&(pc, register)).copied().unwrap_or(0)
    }

    /// Find the next raw position after `pc`, skipping embedded DATA words.
    /// For a valid instruction position, the code length marks end of the function.
    pub fn next(&self, pc: usize) -> usize {
        let mut next = pc + 1;
        while next < self.code.len() && self.code[next].op == Op::Data {
            next += 1;
        }
        next
    }

    /// Resolve a relative jump/for-loop target within this function.
    /// Returns `None` for out-of-range positions, non-jumps or invalid destinations.
    pub fn jump_target(&self, pc: usize) -> Option<usize> {
        let i = self.code.get(pc)?;
        if !matches!(i.op, Op::Jump | Op::ForPrep | Op::ForLoop) {
            return None;
        }
        usize::try_from(pc as i64 + 1 + i64::from(i.sbx))
            .ok()
            .filter(|&t| t < self.code.len())
    }

    pub(crate) fn build(
        p: &Prototype,
        path: &str,
        work: &mut Work,
        target: Target,
    ) -> Result<Self> {
        let code = p
            .code
            .iter()
            .map(|&word| Instruction::decode_for_target(word, target))
            .collect::<Result<Vec<_>>>()?;
        let n = code.len();
        work.charge(n)?;
        let mut f = Self {
            path: path.into(),
            code,
            reads: vec![vec![]; n],
            writes: vec![vec![]; n],
            successors: vec![vec![]; n],
            predecessors: vec![vec![]; n],
            blocks: vec![],
            block_at: vec![None; n],
            reachable: vec![false; n],
            multret_base: vec![None; n],
            uses: BTreeMap::new(),
            children: vec![],
        };
        let mut open = None;
        for pc in 0..n {
            f.multret_base[pc] = open;
            let i = f.code[pc];
            if (i.op == Op::Call && i.c == 0) || (i.op == Op::Vararg && i.b == 0) {
                open = Some(i.a);
            }
            f.reads[pc] = f.reads_at(pc);
            f.writes[pc] = f.writes_at(pc);
            work.charge(f.reads[pc].len() + f.writes[pc].len())?;
            for &r in f.reads[pc].iter().chain(&f.writes[pc]) {
                if u32::from(r) >= p.max_stack {
                    return Err(Error::new(format!(
                        "{path} instruction {pc}: register {r} exceeds stack"
                    )));
                }
            }
            f.successors[pc] = f.successors_at(pc)?;
            work.charge(f.successors[pc].len())?;
            for &s in &f.successors[pc] {
                f.predecessors[s].push(pc);
            }
        }
        // Reachability is separate from use counts: the oracle analyzes even dead definitions.
        if n > 0 && f.code[0].op != Op::Data {
            let mut stack = vec![0];
            while let Some(pc) = stack.pop() {
                if f.reachable[pc] {
                    continue;
                }
                f.reachable[pc] = true;
                stack.extend(&f.successors[pc]);
            }
        }
        f.build_blocks();
        let mut visited = vec![0u32; n];
        let mut generation = 0;
        let mut stack = Vec::new();
        for pc in 0..n {
            for &r in &f.writes[pc] {
                generation += 1;
                let count = f.count_uses(
                    r,
                    &f.successors[pc],
                    &mut visited,
                    generation,
                    &mut stack,
                    work,
                )?;
                f.uses.insert((pc, r), count);
            }
            if f.code[pc].op == Op::TestSet {
                let jump = pc + 1;
                if f.code.get(jump).is_none_or(|i| i.op != Op::Jump) {
                    return Err(Error::new(format!(
                        "{path} instruction {pc}: TESTSET must precede JMP"
                    )));
                }
                let target = f
                    .jump_target(jump)
                    .ok_or_else(|| Error::new("invalid TESTSET jump"))?;
                generation += 1;
                let r = f.code[pc].a;
                let count =
                    f.count_uses(r, &[target], &mut visited, generation, &mut stack, work)?;
                f.uses.insert((pc, r), count);
            }
        }
        for (index, child) in p.children.iter().enumerate() {
            f.children.push(Self::build(
                child,
                &format!("{path}.{index}"),
                work,
                target,
            )?);
        }
        Ok(f)
    }

    fn reads_at(&self, pc: usize) -> Vec<u16> {
        use Op::*;
        let i = self.code[pc];
        let (a, b, c) = (i.a, i.b, i.c);
        let mut r = vec![];
        match i.op {
            Move | Unm | Not | Len | GetField | TestSet => r.push(b),
            GetTable | SelfOp => {
                r.push(b);
                if !Instruction::is_constant(c) {
                    r.push(c);
                }
            }
            SetField => {
                r.push(a);
                if !Instruction::is_constant(c) {
                    r.push(c);
                }
            }
            SetTable => {
                r.push(a);
                for value in [b, c] {
                    if !Instruction::is_constant(value) {
                        r.push(value);
                    }
                }
            }
            Add | Sub | Mul | Div | Mod | Pow | ShiftLeft | ShiftRight | BitwiseAnd | BitwiseOr
            | Eq | Lt | Le => {
                for value in [b, c] {
                    if !Instruction::is_constant(value) {
                        r.push(value);
                    }
                }
            }
            SetGlobal | SetUpvalue | Test => r.push(a),
            Concat => r.extend(b..=c),
            Call | TailCall | Return | SetList => {
                if i.op == SetList {
                    r.push(a);
                }
                let last = if i.op == Return && b == 1 {
                    None
                } else if b == 0 {
                    self.multret_base[pc]
                } else {
                    Some(
                        a + b
                            - if i.op == Return {
                                2
                            } else if i.op == SetList {
                                0
                            } else {
                                1
                            },
                    )
                };
                let first = a + u16::from(i.op == SetList);
                if let Some(last) = last {
                    r.extend(first..=last);
                }
            }
            ForPrep | TForLoop => r.extend(a..=a + 2),
            Closure => {
                let mut p = pc + 1;
                while p < self.code.len() && self.code[p].op == Data {
                    let capture = self.code[p];
                    if capture.a == 1 && capture.bx != u32::from(a) {
                        r.push(capture.bx as u16);
                    }
                    p += 1;
                }
            }
            _ => {}
        }
        r
    }

    fn writes_at(&self, pc: usize) -> Vec<u16> {
        use Op::*;
        let i = self.code[pc];
        let (a, b, c) = (i.a, i.b, i.c);
        match i.op {
            Move | LoadK | LoadBool | GetUpvalue | GetGlobal | GetTable | GetField | Add | Sub
            | Mul | Div | Mod | Pow | ShiftLeft | ShiftRight | BitwiseAnd | BitwiseOr | Unm
            | Not | Len | Concat | Closure | NewTable | ForPrep => {
                vec![a]
            }
            LoadNil => (a..=b).collect(),
            SelfOp => vec![a, a + 1],
            Call if c == 0 => vec![a],
            Call if c > 1 => (a..=a + c - 2).collect(),
            Vararg if b == 0 => vec![a],
            Vararg if b > 1 => (a..=a + b - 2).collect(),
            ForLoop => vec![a, a + 3],
            TForLoop => (a + 2..=a + 2 + c).collect(),
            _ => vec![],
        }
    }

    fn successors_at(&self, pc: usize) -> Result<Vec<usize>> {
        use Op::*;
        let i = self.code[pc];
        let next = self.next(pc);
        let jump = || {
            self.jump_target(pc)
                .ok_or_else(|| Error::new(format!("{} instruction {pc}: invalid jump", self.path)))
        };
        let edges = match i.op {
            Data | Return | TailCall => vec![],
            Jump | ForPrep => vec![jump()?],
            ForLoop => vec![jump()?, next],
            LoadBool if i.c != 0 => vec![pc + 2],
            Eq | Lt | Le | Test | TestSet | TForLoop => vec![pc + 1, pc + 2],
            _ if next < self.code.len() => vec![next],
            _ => vec![],
        };
        for &edge in &edges {
            if edge >= self.code.len() || self.code[edge].op == Data {
                return Err(Error::new(format!(
                    "{} instruction {pc}: execution edge outside code or into DATA",
                    self.path
                )));
            }
        }
        Ok(edges)
    }

    fn build_blocks(&mut self) {
        let mut leaders = BTreeSet::new();
        if !self.code.is_empty() && self.code[0].op != Op::Data {
            leaders.insert(0);
        }
        for pc in 0..self.code.len() {
            if self.code[pc].op == Op::Data {
                continue;
            }
            let next = self.next(pc);
            if self.successors[pc].len() != 1 || self.successors[pc][0] != next {
                leaders.extend(self.successors[pc].iter().copied());
                if next < self.code.len() {
                    leaders.insert(next);
                }
            } else if matches!(self.code[pc].op, Op::Jump | Op::ForPrep) {
                leaders.insert(next);
            }
            if self.predecessors[pc].len() > 1 {
                leaders.insert(pc);
            }
        }
        let starts: Vec<_> = leaders.into_iter().collect();
        for (index, &start) in starts.iter().enumerate() {
            let end = starts.get(index + 1).copied().unwrap_or(self.code.len());
            self.blocks.push(Block {
                start,
                end,
                successors: vec![],
                predecessors: vec![],
                reachable: self.reachable[start],
            });
            self.block_at[start..end].fill(Some(index));
        }
        for index in 0..self.blocks.len() {
            let b = &self.blocks[index];
            let last = (b.start..b.end)
                .rev()
                .find(|&pc| self.code[pc].op != Op::Data)
                .unwrap();
            self.blocks[index].successors = self.successors[last]
                .iter()
                .filter_map(|&pc| self.block_at[pc])
                .collect();
        }
        for index in 0..self.blocks.len() {
            for successor in self.blocks[index].successors.clone() {
                self.blocks[successor].predecessors.push(index);
            }
        }
    }

    fn count_uses(
        &self,
        reg: u16,
        start: &[usize],
        visited: &mut [u32],
        generation: u32,
        stack: &mut Vec<usize>,
        work: &mut Work,
    ) -> Result<usize> {
        stack.clear();
        stack.extend(start);
        let mut n = 0;
        while let Some(pc) = stack.pop() {
            work.charge(1)?;
            if visited[pc] == generation {
                continue;
            }
            visited[pc] = generation;
            if self.reads[pc].contains(&reg) {
                n += 1;
            }
            let i = self.code[pc];
            let killed = self.writes[pc].contains(&reg)
                || (i.op == Op::Call && i.c == 0 && reg >= i.a)
                || (i.op == Op::Vararg && i.b == 0 && reg >= i.a);
            if killed {
                continue;
            }
            if i.op == Op::TestSet && i.a == reg {
                stack.push(pc + 2);
            } else {
                stack.extend(&self.successors[pc]);
            }
        }
        Ok(n)
    }
}
