//! Expression-descriptor code generator ported from hksc's T6 pipeline.
use super::{
    codegen::{Constants, patch_jump},
    parser::{Block, Expr, Statement},
};
use crate::{
    Error, Result,
    bytecode::{
        Constant, Prototype, Target,
        opcode::{self as op, Instruction},
    },
    hash,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum K {
    Nil,
    False,
    True,
    Num,
    Const,
    Local,
    Up,
    Global,
    Index,
    Reg,
    Reloc,
    Call,
    Vararg,
    Jump,
}
#[derive(Clone, Debug)]
struct E {
    k: K,
    i: usize,
    a: usize,
    n: u32,
    t: Vec<usize>,
    f: Vec<usize>,
}
impl E {
    fn new(k: K, i: usize) -> Self {
        Self {
            k,
            i,
            a: 0,
            n: 0,
            t: vec![],
            f: vec![],
        }
    }
    fn num(n: u32) -> Self {
        Self {
            n,
            ..Self::new(K::Num, 0)
        }
    }
    fn jumps(&self) -> bool {
        !self.t.is_empty() || !self.f.is_empty()
    }
    fn multi(&self) -> bool {
        matches!(self.k, K::Call | K::Vararg)
    }
}
struct Local {
    name: Vec<u8>,
    captured: bool,
}
struct Up {
    name: Vec<u8>,
    local: bool,
    index: usize,
}
struct Scope {
    base: usize,
    looping: bool,
    breaks: Vec<usize>,
}
struct F {
    code: Vec<u32>,
    constants: Constants,
    children: Vec<Prototype>,
    locals: Vec<Local>,
    up: Vec<Up>,
    next: usize,
    max: usize,
    pending: Vec<usize>,
    last_target: usize,
    scopes: Vec<Scope>,
    params: usize,
    vararg: bool,
    name: Option<String>,
}
impl F {
    fn new(params: usize, vararg: bool, name: Option<String>) -> Self {
        Self {
            code: vec![],
            constants: Constants::default(),
            children: vec![],
            locals: vec![],
            up: vec![],
            next: 0,
            max: 2,
            pending: vec![],
            last_target: 0,
            scopes: vec![],
            params,
            vararg,
            name,
        }
    }
}
pub(super) struct Engine {
    frames: Vec<F>,
    identity: String,
    target: Target,
}

use super::ir::{BITWISE_AND, BITWISE_OR, SHIFT_LEFT, SHIFT_RIGHT};

// Match x64 CVTTSS2SI, including its integer-indefinite result on overflow/NaN.
// Rust's float-to-int cast saturates, so it cannot express those cases alone.
fn bitwise_integer(n: f32) -> i32 {
    if !(-2147483648.0..2147483648.0).contains(&n) {
        i32::MIN
    } else {
        n as i32
    }
}

fn fold_bitwise(operator: &str, a: f32, b: f32) -> Option<f32> {
    let a = bitwise_integer(a);
    let b = bitwise_integer(b);
    Some(match operator {
        "<<" => a.wrapping_shl(b as u32),
        ">>" => a.wrapping_shr(b as u32),
        "&" => a & b,
        "|" => a | b,
        _ => return None,
    } as f32)
}

impl Engine {
    pub fn main(body: &Block, identity: String, target: Target) -> Result<Prototype> {
        let mut s = Self {
            frames: vec![F::new(0, true, Some("(main chunk)".into()))],
            identity,
            target,
        };
        s.block(body)?;
        s.finish().map(|(p, _)| p)
    }
    fn f(&mut self) -> &mut F {
        self.frames.last_mut().unwrap()
    }
    fn pc(&self) -> usize {
        self.frames.last().unwrap().code.len()
    }
    fn active(&self) -> usize {
        self.frames.last().unwrap().locals.len()
    }
    fn reserve(&mut self, n: usize) -> Result<()> {
        let f = self.f();
        if f.next + n >= 250 {
            return Err(Error::new("register limit exceeded"));
        }
        f.next += n;
        f.max = f.max.max(f.next);
        Ok(())
    }
    fn free(&mut self, r: usize) -> Result<()> {
        if r < 256 && r >= self.active() {
            let f = self.f();
            if f.next == 0 || r != f.next - 1 {
                return Err(Error::new(format!(
                    "temporary register lifetime mismatch: r{r}, next={}",
                    f.next
                )));
            }
            f.next -= 1;
        }
        Ok(())
    }
    fn free_exp(&mut self, e: &E) -> Result<()> {
        if e.k == K::Reg {
            self.free(e.i)?;
        }
        Ok(())
    }
    fn patchtest(&mut self, j: usize, reg: Option<usize>) -> Result<bool> {
        if j == 0 {
            return Ok(false);
        }
        let i = Instruction(self.f().code[j - 1]);
        if i.opcode() != op::TESTSET {
            return Ok(false);
        }
        self.f().code[j - 1] = if reg.is_some_and(|r| r != i.b() as usize) {
            Instruction::abc(op::TESTSET, reg.unwrap() as u8, i.b(), i.c())?.0
        } else {
            Instruction::abc(op::TEST, i.b(), 0, i.c())?.0
        };
        Ok(true)
    }
    fn patches(
        &mut self,
        list: Vec<usize>,
        target: usize,
        reg: Option<usize>,
        default: usize,
    ) -> Result<()> {
        for j in list {
            let to = if self.patchtest(j, reg)? {
                target
            } else {
                default
            };
            patch_jump(&mut self.f().code, j, to)?;
        }
        Ok(())
    }
    fn here(&mut self, list: Vec<usize>) {
        let pc = self.pc();
        let f = self.f();
        f.last_target = pc;
        f.pending.extend(list);
    }
    fn emit(&mut self, word: u32) -> Result<usize> {
        let pc = self.pc();
        let pending = std::mem::take(&mut self.f().pending);
        self.patches(pending, pc, None, pc)?;
        self.f().code.push(word);
        Ok(pc)
    }
    fn abc(&mut self, op: u8, a: usize, b: usize, c: usize) -> Result<usize> {
        if a > 255
            || b > 511
            || c > 511
            || (b > 255
                && !(SHIFT_LEFT..=BITWISE_OR + 1).contains(&op)
                && !matches!(
                    crate::assembly_operands::role(op, 1),
                    crate::assembly_operands::Role::Rk
                ))
        {
            return Err(Error::new("instruction operand overflow"));
        }
        self.emit(Instruction::abc(op | ((b >> 8) as u8), a as u8, b as u8, c as u16)?.0)
    }
    fn abx(&mut self, op: u8, a: usize, b: usize) -> Result<usize> {
        if a > 255 || b > 0x1ffff {
            return Err(Error::new("instruction operand overflow"));
        }
        self.emit(Instruction::abx(op, a as u8, b as u32)?.0)
    }
    fn jump(&mut self) -> Result<Vec<usize>> {
        let pending = std::mem::take(&mut self.f().pending);
        let pc = self.abx(op::JMP, 0, 65534)?;
        let mut result = vec![pc];
        result.extend(pending);
        Ok(result)
    }
    fn label(&mut self) -> usize {
        let pc = self.pc();
        self.f().last_target = pc;
        pc
    }
    fn patch(&mut self, list: Vec<usize>, target: usize) -> Result<()> {
        if target == self.pc() {
            self.here(list);
            Ok(())
        } else {
            self.patches(list, target, None, target)
        }
    }
    fn set_a(&mut self, pc: usize, a: usize) -> Result<()> {
        if a > 255 {
            return Err(Error::new("instruction operand overflow"));
        }
        self.f().code[pc] = (self.f().code[pc] & !255) | a as u32;
        Ok(())
    }
    fn set_b(&mut self, pc: usize, b: usize) -> Result<()> {
        if b > 255 {
            return Err(Error::new("instruction operand overflow"));
        }
        self.f().code[pc] = (self.f().code[pc] & !(255 << 17)) | ((b as u32) << 17);
        Ok(())
    }
    fn set_c(&mut self, pc: usize, c: usize) -> Result<()> {
        if c > 511 {
            return Err(Error::new("instruction operand overflow"));
        }
        self.f().code[pc] = (self.f().code[pc] & !(511 << 8)) | ((c as u32) << 8);
        Ok(())
    }
    fn constant(&mut self, k: Constant) -> Result<usize> {
        Ok(self.f().constants.intern(k)? as usize)
    }
    fn string(&mut self, s: &[u8]) -> Result<E> {
        let mut bytes = s.to_vec();
        bytes.push(0);
        Ok(E::new(
            K::Const,
            self.constant(Constant::String(Some(bytes)))?,
        ))
    }
    fn nil(&mut self, from: usize, n: usize) -> Result<()> {
        if n == 0 {
            return Ok(());
        }
        let pc = self.pc();
        if pc > self.f().last_target && pc > 0 {
            let p = Instruction(self.f().code[pc - 1]);
            if p.opcode() == op::LOADNIL && p.a() as usize <= from && from <= p.b() as usize + 1 {
                if from + n - 1 > p.b() as usize {
                    self.set_b(pc - 1, from + n - 1)?;
                }
                return Ok(());
            }
        }
        self.abc(op::LOADNIL, from, from + n - 1, 0)?;
        Ok(())
    }
    fn discharge(&mut self, e: &mut E) -> Result<()> {
        match e.k {
            K::Local => e.k = K::Reg,
            K::Up => {
                e.i = self.abc(op::GETUPVAL, 0, e.i, 0)?;
                e.k = K::Reloc;
            }
            K::Global => {
                e.i = self.abx(op::GETGLOBAL, 0, e.i)?;
                e.k = K::Reloc;
            }
            K::Index => {
                self.free(e.a)?;
                self.free(e.i)?;
                e.i = self.abc(op::GETTABLE, 0, e.i, e.a)?;
                e.k = K::Reloc;
                self.abx(op::DATA, 0, 0)?;
                self.abx(op::DATA, 0, 0)?;
            }
            K::Call => {
                e.i = Instruction(self.f().code[e.i]).a() as usize;
                e.k = K::Reg;
            }
            K::Vararg => {
                self.set_b(e.i, 2)?;
                e.k = K::Reloc;
            }
            _ => {}
        }
        Ok(())
    }
    fn discharge_reg(&mut self, e: &mut E, reg: usize) -> Result<()> {
        self.discharge(e)?;
        match e.k {
            K::Nil => self.nil(reg, 1)?,
            K::False | K::True => {
                self.abc(op::LOADBOOL, reg, usize::from(e.k == K::True), 0)?;
            }
            K::Const => {
                self.abx(op::LOADK, reg, e.i)?;
            }
            K::Num => {
                let k = self.constant(Constant::Number(e.n))?;
                self.abx(op::LOADK, reg, k)?;
            }
            K::Reloc => self.set_a(e.i, reg)?,
            K::Reg => {
                if reg != e.i {
                    self.abc(op::MOVE, reg, e.i, 0)?;
                }
            }
            K::Jump => return Ok(()),
            _ => return Err(Error::new("invalid expression discharge")),
        }
        e.k = K::Reg;
        e.i = reg;
        Ok(())
    }
    fn exp_reg(&mut self, e: &mut E, reg: usize) -> Result<()> {
        self.discharge_reg(e, reg)?;
        if e.k == K::Jump {
            e.t.push(e.i);
        }
        if e.jumps() {
            let needs = e.t.iter().chain(&e.f).any(|&j| {
                j == 0
                    || Instruction(self.frames.last().unwrap().code[j - 1]).opcode() != op::TESTSET
            });
            let mut pf = self.pc();
            let mut pt = self.pc();
            if needs {
                let fj = if e.k != K::Jump { self.jump()? } else { vec![] };
                self.label();
                pf = self.abc(op::LOADBOOL, reg, 0, 1)?;
                self.label();
                pt = self.abc(op::LOADBOOL, reg, 1, 0)?;
                self.here(fj);
            }
            let end = self.label();
            self.patches(std::mem::take(&mut e.f), end, Some(reg), pf)?;
            self.patches(std::mem::take(&mut e.t), end, Some(reg), pt)?;
        }
        e.k = K::Reg;
        e.i = reg;
        Ok(())
    }
    fn next_reg(&mut self, e: &mut E) -> Result<usize> {
        self.discharge(e)?;
        self.free_exp(e)?;
        self.reserve(1)?;
        let reg = self.f().next - 1;
        self.exp_reg(e, reg)?;
        Ok(reg)
    }
    fn any_reg(&mut self, e: &mut E) -> Result<usize> {
        self.discharge(e)?;
        if e.k == K::Reg {
            if !e.jumps() {
                return Ok(e.i);
            }
            if e.i >= self.active() {
                self.exp_reg(e, e.i)?;
                return Ok(e.i);
            }
        }
        self.next_reg(e)
    }
    fn rk(&mut self, e: &mut E) -> Result<usize> {
        if e.jumps() {
            self.any_reg(e)?;
        } else {
            self.discharge(e)?;
        }
        if matches!(e.k, K::Nil | K::False | K::True | K::Num)
            && self.f().constants.values().len() <= 255
        {
            let value = match e.k {
                K::Nil => Constant::Nil,
                K::Num => Constant::Number(e.n),
                _ => Constant::Boolean(u8::from(e.k == K::True)),
            };
            e.i = self.constant(value)?;
            e.k = K::Const;
        }
        if e.k == K::Const && e.i <= 255 {
            return Ok(e.i | 256);
        }
        self.any_reg(e)
    }
    fn returns(&mut self, e: &mut E, n: Option<usize>) -> Result<()> {
        let b = n.map_or(0, |n| n + 1);
        if e.k == K::Call {
            self.set_c(e.i, b)?;
        } else if e.k == K::Vararg {
            self.set_b(e.i, b)?;
            let next = self.f().next;
            self.set_a(e.i, next)?;
            self.reserve(1)?;
        }
        Ok(())
    }
    fn jump_condition(&mut self, e: &mut E, cond: bool) -> Result<Vec<usize>> {
        if e.k == K::Reloc {
            let i = Instruction(self.f().code[e.i]);
            if i.opcode() == op::NOT {
                self.f().code.pop();
                self.abc(op::TEST, i.b() as usize, 0, usize::from(!cond))?;
                return self.jump();
            }
        }
        if e.k != K::Reg {
            self.reserve(1)?;
            let r = self.f().next - 1;
            self.discharge_reg(e, r)?;
        }
        self.free_exp(e)?;
        self.abc(op::TESTSET, 255, e.i, usize::from(cond))?;
        self.jump()
    }
    fn invert(&mut self, e: &E) -> Result<()> {
        let pc = e.i - 1;
        let a = Instruction(self.f().code[pc]).a();
        self.set_a(pc, usize::from(a == 0))
    }
    fn go(&mut self, e: &mut E, truth: bool) -> Result<()> {
        self.discharge(e)?;
        let list = match e.k {
            K::Const | K::Num | K::True if truth => vec![],
            K::Nil | K::False if !truth => vec![],
            K::False if truth => self.jump()?,
            K::True if !truth => self.jump()?,
            K::Jump => {
                if truth {
                    self.invert(e)?;
                }
                vec![e.i]
            }
            _ => self.jump_condition(e, !truth)?,
        };
        if truth {
            e.f.extend(list);
            self.here(std::mem::take(&mut e.t));
        } else {
            e.t.extend(list);
            self.here(std::mem::take(&mut e.f));
        }
        Ok(())
    }
    fn resolve(&mut self, frame: usize, name: &[u8]) -> Result<E> {
        if let Some(i) = self.frames[frame]
            .locals
            .iter()
            .rposition(|l| l.name == name)
        {
            return Ok(E::new(K::Local, i));
        }
        if frame == 0 {
            return Ok(E::new(K::Global, 0));
        }
        let parent = self.resolve(frame - 1, name)?;
        if parent.k == K::Global {
            return Ok(parent);
        }
        if parent.k == K::Local {
            self.frames[frame - 1].locals[parent.i].captured = true;
        }
        let up = &mut self.frames[frame].up;
        let i = if let Some(i) = up.iter().position(|u| u.name == name) {
            i
        } else {
            // T7 shipping closures exceed T6's 60-upvalue source limit. Use
            // the existing codec's supported bound of 255 for this target.
            let limit = if self.target.generation().has_bitwise() {
                255
            } else {
                60
            };
            if up.len() >= limit {
                return Err(Error::new("upvalue limit exceeded"));
            }
            up.push(Up {
                name: name.to_vec(),
                local: parent.k == K::Local,
                index: parent.i,
            });
            up.len() - 1
        };
        Ok(E::new(K::Up, i))
    }
    fn expr(&mut self, expr: &Expr) -> Result<E> {
        match expr {
            Expr::Nil => Ok(E::new(K::Nil, 0)),
            Expr::Bool(b) => Ok(E::new(if *b { K::True } else { K::False }, 0)),
            Expr::Number(Constant::Number(n)) => Ok(E::num(*n)),
            Expr::Number(c) => Ok(E::new(K::Const, self.constant(c.clone())?)),
            Expr::String(s) => self.string(s),
            Expr::HashName(s) => Ok(E::new(
                K::Const,
                self.constant(Constant::XHash(crate::hash::xhash(s)))?,
            )),
            Expr::Name(n) => {
                let mut e = self.resolve(self.frames.len() - 1, n)?;
                if e.k == K::Global {
                    e.i = self.string(n)?.i;
                }
                Ok(e)
            }
            Expr::Vararg => Ok(E::new(K::Vararg, self.abc(op::VARARG, 0, 1, 0)?)),
            Expr::Group(e) => {
                let mut e = self.expr(e)?;
                self.discharge(&mut e)?;
                Ok(e)
            }
            Expr::Index(base, key) => {
                let mut base = self.expr(base)?;
                let r = self.any_reg(&mut base)?;
                let mut key = self.expr(key)?;
                let k = self.rk(&mut key)?;
                let mut e = E::new(K::Index, r);
                e.a = k;
                Ok(e)
            }
            Expr::Function {
                params,
                vararg,
                body,
            } => self.closure(params, *vararg, body, None),
            Expr::Call {
                function,
                method,
                args,
            } => {
                let mut f = self.expr(function)?;
                if let Some(name) = method {
                    let mut key = if let Some(name) = name.strip_prefix(b"@") {
                        E::new(
                            K::Const,
                            self.constant(Constant::XHash(crate::hash::xhash(name)))?,
                        )
                    } else {
                        self.string(name)?
                    };
                    let r = self.any_reg(&mut f)?;
                    self.free_exp(&f)?;
                    let base = self.f().next;
                    self.reserve(2)?;
                    let k = self.rk(&mut key)?;
                    self.abc(op::SELF, base, r, k)?;
                    self.free_exp(&key)?;
                    f = E::new(K::Reg, base);
                } else {
                    self.next_reg(&mut f)?;
                }
                let base = f.i;
                let mut last = None;
                for (i, arg) in args.iter().enumerate() {
                    let mut arg = self.expr(arg)?;
                    if i + 1 < args.len() {
                        self.next_reg(&mut arg)?;
                    } else {
                        last = Some(arg);
                    }
                }
                let mut open = false;
                if let Some(mut last) = last {
                    if last.multi() {
                        self.returns(&mut last, None)?;
                        open = true;
                    } else {
                        self.next_reg(&mut last)?;
                    }
                }
                let n = if open { 0 } else { self.f().next - base };
                let pc = self.abc(op::CALL, base, n, 2)?;
                self.f().next = base + 1;
                Ok(E::new(K::Call, pc))
            }
            Expr::Unary(op, arg) => {
                let mut e = self.expr(arg)?;
                match op.as_str() {
                    "-" => {
                        if e.k == K::Num && !e.jumps() {
                            e.n = (-f32::from_bits(e.n)).to_bits();
                        } else {
                            self.any_reg(&mut e)?;
                            let r = self.rk(&mut e)?;
                            self.free_exp(&e)?;
                            e = E::new(K::Reloc, self.abc(op::UNM, 0, r, 0)?);
                        }
                    }
                    "#" => {
                        self.any_reg(&mut e)?;
                        let r = self.rk(&mut e)?;
                        self.free_exp(&e)?;
                        e = E::new(K::Reloc, self.abc(op::LEN, 0, r, 0)?);
                    }
                    "not" => {
                        self.discharge(&mut e)?;
                        match e.k {
                            K::Nil | K::False => e.k = K::True,
                            K::Num | K::Const | K::True => e.k = K::False,
                            K::Jump => self.invert(&e)?,
                            _ => {
                                if e.k != K::Reg {
                                    self.reserve(1)?;
                                    let r = self.f().next - 1;
                                    self.discharge_reg(&mut e, r)?;
                                }
                                self.free_exp(&e)?;
                                e.i = self.abc(op::NOT, 0, e.i, 0)?;
                                e.k = K::Reloc;
                            }
                        }
                        std::mem::swap(&mut e.t, &mut e.f);
                        for &j in e.t.iter().chain(&e.f) {
                            self.patchtest(j, None)?;
                        }
                    }
                    _ => return Err(Error::new("unknown unary operator")),
                }
                Ok(e)
            }
            Expr::Binary(op, left, right) => {
                let mut l = self.expr(left)?;
                match op.as_str() {
                    "and" => self.go(&mut l, true)?,
                    "or" => self.go(&mut l, false)?,
                    ".." => {
                        self.next_reg(&mut l)?;
                    }
                    "+" | "-" | "*" | "/" | "%" | "^" | "<<" | ">>" | "&" | "|" => {
                        if l.k != K::Num || l.jumps() {
                            self.rk(&mut l)?;
                        }
                    }
                    _ => {
                        self.rk(&mut l)?;
                    }
                }
                let mut r = self.expr(right)?;
                match op.as_str() {
                    "and" | "or" => {
                        self.discharge(&mut r)?;
                        if op == "and" {
                            r.f.extend(l.f);
                        } else {
                            r.t.extend(l.t);
                        }
                        Ok(r)
                    }
                    ".." => {
                        if r.jumps() {
                            self.any_reg(&mut r)?;
                        } else {
                            self.discharge(&mut r)?;
                        }
                        if r.k == K::Reloc && Instruction(self.f().code[r.i]).opcode() == op::CONCAT
                        {
                            self.free_exp(&l)?;
                            self.set_b(r.i, l.i)?;
                            Ok(r)
                        } else {
                            self.next_reg(&mut r)?;
                            let b = l.i;
                            let c = r.i;
                            self.free_exp(&r)?;
                            self.free_exp(&l)?;
                            Ok(E::new(K::Reloc, self.abc(op::CONCAT, 0, b, c)?))
                        }
                    }
                    "+" | "-" | "*" | "/" | "%" | "^" | "<<" | ">>" | "&" | "|" => {
                        if l.k == K::Num && r.k == K::Num && !l.jumps() && !r.jumps() {
                            let a = f32::from_bits(l.n);
                            let b = f32::from_bits(r.n);
                            let n = match op.as_str() {
                                "+" => Some(a + b),
                                "-" => Some(a - b),
                                "*" => Some(a * b),
                                "/" if b != 0.0 => Some(a / b),
                                "%" if b != 0.0 => Some(
                                    (f64::from(a) - f64::from((a / b).floor()) * f64::from(b))
                                        as f32,
                                ),
                                "^" => Some(f64::from(a).powf(f64::from(b)) as f32),
                                _ => fold_bitwise(op, a, b),
                            };
                            if let Some(n) = n.filter(|v| !v.is_nan()) {
                                return Ok(E::num(n.to_bits()));
                            }
                        }
                        let c = self.rk(&mut r)?;
                        let b = self.rk(&mut l)?;
                        if b > c {
                            self.free_exp(&l)?;
                            self.free_exp(&r)?;
                        } else {
                            self.free_exp(&r)?;
                            self.free_exp(&l)?;
                        }
                        let op = match op.as_str() {
                            "+" => op::ADD,
                            "-" => op::SUB,
                            "*" => op::MUL,
                            "/" => op::DIV,
                            "%" => op::MOD,
                            "<<" => SHIFT_LEFT,
                            ">>" => SHIFT_RIGHT,
                            "&" => BITWISE_AND,
                            "|" => BITWISE_OR,
                            _ => op::POW,
                        };
                        Ok(E::new(K::Reloc, self.abc(op, 0, b, c)?))
                    }
                    _ => {
                        let mut b = self.rk(&mut l)?;
                        let mut c = self.rk(&mut r)?;
                        self.free_exp(&r)?;
                        self.free_exp(&l)?;
                        let (opcode, mut cond) = match op.as_str() {
                            "==" => (op::EQ, 1),
                            "~=" => (op::EQ, 0),
                            "<" => (op::LT, 1),
                            "<=" => (op::LE, 1),
                            ">" => (op::LT, 0),
                            ">=" => (op::LE, 0),
                            _ => return Err(Error::new("unknown comparison")),
                        };
                        if cond == 0 && opcode != op::EQ {
                            std::mem::swap(&mut b, &mut c);
                            cond = 1;
                        }
                        self.abc(opcode, cond, b, c)?;
                        let jumps = self.jump()?;
                        let mut e = E::new(K::Jump, jumps[0]);
                        e.t.extend(jumps.into_iter().skip(1));
                        Ok(e)
                    }
                }
            }
            Expr::Table(fields) => {
                let pc = self.abc(op::NEWTABLE, 0, 0, 0)?;
                let mut table = E::new(K::Reloc, pc);
                self.next_reg(&mut table)?;
                let base = table.i;
                let mut na = 0;
                let mut nh = 0;
                let mut pending: Option<E> = None;
                let mut tostore = 0;
                for (key, value) in fields {
                    if let Some(mut previous) = pending.take() {
                        self.next_reg(&mut previous)?;
                        if tostore == 50 {
                            self.setlist(base, na, Some(tostore))?;
                            tostore = 0;
                        }
                    }
                    if let Some(key) = key {
                        let next = self.f().next;
                        let mut key = self.expr(key)?;
                        let b = self.rk(&mut key)?;
                        let mut value = self.expr(value)?;
                        let c = self.rk(&mut value)?;
                        self.abc(op::SETTABLE, base, b, c)?;
                        self.f().next = next;
                        nh += 1;
                    } else {
                        pending = Some(self.expr(value)?);
                        na += 1;
                        tostore += 1;
                    }
                }
                if let Some(mut last) = pending {
                    if last.multi() {
                        self.returns(&mut last, None)?;
                        self.setlist(base, na, None)?;
                        na -= 1;
                    } else {
                        self.next_reg(&mut last)?;
                        self.setlist(base, na, Some(tostore))?;
                    }
                } else if tostore > 0 {
                    self.setlist(base, na, Some(tostore))?;
                }
                self.set_b(pc, int2fb(na))?;
                self.set_c(pc, int2fb(nh))?;
                Ok(table)
            }
        }
    }
    fn setlist(&mut self, base: usize, nelems: usize, n: Option<usize>) -> Result<()> {
        let c = (nelems - 1) / 50 + 1;
        let b = n.unwrap_or(0);
        if c <= 511 {
            self.abc(op::SETLIST, base, b, c)?;
        } else {
            self.abc(op::SETLIST, base, b, 0)?;
            self.abx(op::DATA, 0, c)?;
        }
        self.f().next = base + 1;
        Ok(())
    }
    fn closure(
        &mut self,
        params: &[Vec<u8>],
        vararg: bool,
        body: &Block,
        name: Option<String>,
    ) -> Result<E> {
        self.frames.push(F::new(params.len(), vararg, name));
        for name in params {
            self.f().locals.push(Local {
                name: name.clone(),
                captured: false,
            });
            self.reserve(1)?;
        }
        self.block(body)?;
        let (proto, up) = self.finish()?;
        let index = self.f().children.len();
        self.f().children.push(proto);
        let pc = self.abx(op::CLOSURE, 0, index)?;
        for u in up {
            self.abx(op::DATA, if u.local { 1 } else { 2 }, u.index)?;
        }
        Ok(E::new(K::Reloc, pc))
    }
    fn finish(&mut self) -> Result<(Prototype, Vec<Up>)> {
        self.abc(op::RETURN, 0, 1, 0)?;
        let f = self.frames.pop().unwrap();
        let mut name = f.name;
        if let Some(name) = &mut name {
            name.truncate(511);
        }
        let hash = hash::function_hash_for_target(&self.identity, name.as_deref(), self.target);
        let p = Prototype {
            upvalues: f.up.len() as u32,
            parameters: f.params as u32,
            vararg: if f.vararg { 2 } else { 0 },
            max_stack: f.max as u32,
            code_padding: vec![],
            code: f.code,
            constants: f.constants.values().to_vec(),
            hash: Some(hash),
            children: f.children,
        };
        Ok((p, f.up))
    }
    fn enter_scope(&mut self, looping: bool) {
        let base = self.active();
        self.f().scopes.push(Scope {
            base,
            looping,
            breaks: vec![],
        });
    }
    fn leave_scope(&mut self) -> Result<()> {
        let scope = self
            .f()
            .scopes
            .pop()
            .ok_or_else(|| Error::new("missing lexical scope"))?;
        if self.f().locals[scope.base..].iter().any(|l| l.captured) {
            self.abc(op::CLOSE, scope.base, 0, 0)?;
        }
        self.f().locals.truncate(scope.base);
        self.f().next = scope.base;
        self.here(scope.breaks);
        Ok(())
    }
    fn scoped(&mut self, body: &Block) -> Result<()> {
        self.enter_scope(false);
        self.block(body)?;
        self.leave_scope()
    }
    fn block(&mut self, body: &Block) -> Result<()> {
        for stmt in body {
            self.statement(stmt)?;
            self.f().next = self.active();
        }
        Ok(())
    }
    fn declare(&mut self, name: &[u8]) -> Result<()> {
        if self.active() >= 200 {
            return Err(Error::new("too many local variables"));
        }
        self.f().locals.push(Local {
            name: name.to_vec(),
            captured: false,
        });
        Ok(())
    }
    fn explist(&mut self, values: &[Expr]) -> Result<Option<E>> {
        let mut last = None;
        for value in values {
            if let Some(mut prev) = last.take() {
                self.next_reg(&mut prev)?;
            }
            last = Some(self.expr(value)?);
        }
        Ok(last)
    }
    fn adjust(&mut self, nvars: usize, nexpr: usize, mut last: Option<E>) -> Result<()> {
        let extra = nvars as isize - nexpr as isize;
        if let Some(e) = last.as_mut().filter(|e| e.multi()) {
            let results = (extra + 1).max(0) as usize;
            self.returns(e, Some(results))?;
            if results > 1 {
                self.reserve(results - 1)?;
            }
        } else {
            if let Some(e) = last.as_mut() {
                self.next_reg(e)?;
            }
            if extra > 0 {
                let base = self.f().next;
                self.reserve(extra as usize)?;
                self.nil(base, extra as usize)?;
            }
        }
        if extra < 0 {
            self.f().next = self
                .f()
                .next
                .checked_sub((-extra) as usize)
                .ok_or_else(|| Error::new("assignment register underflow"))?;
        }
        Ok(())
    }
    fn store(&mut self, var: &E, value: &mut E) -> Result<()> {
        match var.k {
            K::Local => {
                self.free_exp(value)?;
                self.exp_reg(value, var.i)?;
            }
            K::Up => {
                let reg = self.any_reg(value)?;
                self.abc(op::SETUPVAL, reg, var.i, 0)?;
                self.free_exp(value)?;
            }
            K::Global => {
                let reg = self.any_reg(value)?;
                self.abx(op::SETGLOBAL, reg, var.i)?;
                self.free_exp(value)?;
            }
            K::Index => {
                let r = self.rk(value)?;
                self.abc(op::SETTABLE, var.i, var.a, r)?;
                self.free_exp(value)?;
            }
            _ => return Err(Error::new("invalid store target")),
        }
        Ok(())
    }
    fn condition(&mut self, condition: &Expr) -> Result<Vec<usize>> {
        let mut e = self.expr(condition)?;
        if e.k == K::Nil {
            e.k = K::False;
        }
        self.go(&mut e, true)?;
        Ok(e.f)
    }
    fn do_break(&mut self) -> Result<()> {
        let f = self.f();
        let index = f
            .scopes
            .iter()
            .rposition(|b| b.looping)
            .ok_or_else(|| Error::new("break outside loop"))?;
        let base = f.scopes[index].base;
        if f.locals[base..].iter().any(|l| l.captured) {
            self.abc(op::CLOSE, base, 0, 0)?;
        }
        let list = self.jump()?;
        self.f().scopes[index].breaks.extend(list);
        Ok(())
    }
    fn statement(&mut self, stmt: &Statement) -> Result<()> {
        match stmt {
            Statement::Local(names, values) => {
                let last = self.explist(values)?;
                self.adjust(names.len(), values.len(), last)?;
                for name in names {
                    self.declare(name)?;
                }
            }
            Statement::LocalFunction(name, expr) => {
                let reg = self.f().next;
                self.declare(name)?;
                self.reserve(1)?;
                let Expr::Function {
                    params,
                    vararg,
                    body,
                } = expr
                else {
                    return Err(Error::new("expected function"));
                };
                let mut value = self.closure(
                    params,
                    *vararg,
                    body,
                    Some(String::from_utf8_lossy(name).into_owned()),
                )?;
                self.store(&E::new(K::Local, reg), &mut value)?;
            }
            Statement::Function(target, expr, method) => {
                let var = self.expr(target)?;
                let Expr::Function {
                    params,
                    vararg,
                    body,
                } = expr
                else {
                    return Err(Error::new("expected function"));
                };
                let mut name = function_name(target);
                if *method
                    && let Some(name) = &mut name
                    && let Some(index) = name.rfind('.')
                {
                    name.replace_range(index..index + 1, ":");
                }
                let mut value = self.closure(params, *vararg, body, name)?;
                self.store(&var, &mut value)?;
            }
            Statement::Assign(targets, values) => {
                let mut vars: Vec<E> = vec![];
                for target in targets {
                    let var = self.expr(target)?;
                    if var.k == K::Local {
                        let next = self.f().next;
                        let mut conflict = false;
                        for previous in &mut vars {
                            if previous.k == K::Index {
                                if previous.i == var.i {
                                    previous.i = next;
                                    conflict = true;
                                }
                                if previous.a == var.i {
                                    previous.a = next;
                                    conflict = true;
                                }
                            }
                        }
                        if conflict {
                            self.abc(op::MOVE, next, var.i, 0)?;
                            self.reserve(1)?;
                        }
                    }
                    vars.push(var);
                }
                let last = self.explist(values)?;
                if targets.len() == values.len() {
                    let mut value = last.ok_or_else(|| Error::new("missing assignment value"))?;
                    self.discharge(&mut value)?;
                    self.store(vars.last().unwrap(), &mut value)?;
                    vars.pop();
                } else {
                    self.adjust(targets.len(), values.len(), last)?;
                }
                for var in vars.iter().rev() {
                    let reg = self
                        .f()
                        .next
                        .checked_sub(1)
                        .ok_or_else(|| Error::new("assignment stack underflow"))?;
                    self.store(var, &mut E::new(K::Reg, reg))?;
                }
            }
            Statement::Call(expr) => {
                let e = self.expr(expr)?;
                if e.k != K::Call {
                    return Err(Error::new("expected call"));
                }
                self.set_c(e.i, 1)?;
            }
            Statement::Return(values) => {
                let first;
                let count;
                if values.is_empty() {
                    first = 0;
                    count = 1;
                } else {
                    let mut last = self.explist(values)?.unwrap();
                    if last.multi() {
                        self.returns(&mut last, None)?;
                        if last.k == K::Call && values.len() == 1 {
                            let i = Instruction(self.f().code[last.i]);
                            self.f().code[last.i] =
                                (i.0 & 0x1ffffff) | (u32::from(op::TAILCALL) << 25);
                        }
                        first = self.active();
                        count = 0;
                    } else {
                        first = if values.len() == 1 {
                            self.any_reg(&mut last)?
                        } else {
                            self.next_reg(&mut last)?;
                            self.active()
                        };
                        count = values.len() + 1;
                    }
                }
                self.abc(op::RETURN, first, count, 0)?;
            }
            Statement::Do(body) => self.scoped(body)?,
            Statement::Break => self.do_break()?,
            Statement::While(condition, body) => {
                let start = self.label();
                let exit = self.condition(condition)?;
                self.enter_scope(true);
                self.scoped(body)?;
                let back = self.jump()?;
                self.patch(back, start)?;
                self.leave_scope()?;
                self.here(exit);
            }
            Statement::Repeat(body, condition) => {
                let start = self.label();
                self.enter_scope(true);
                self.enter_scope(false);
                self.block(body)?;
                let exit = self.condition(condition)?;
                let base = self.f().scopes.last().unwrap().base;
                if !self.f().locals[base..].iter().any(|l| l.captured) {
                    self.leave_scope()?;
                    self.patch(exit, start)?;
                } else {
                    self.do_break()?;
                    self.here(exit);
                    self.leave_scope()?;
                    let back = self.jump()?;
                    self.patch(back, start)?;
                }
                self.leave_scope()?;
            }
            Statement::If(branches, otherwise) => {
                let mut escapes = vec![];
                for (i, (condition, body)) in branches.iter().enumerate() {
                    let exit = self.condition(condition)?;
                    self.scoped(body)?;
                    if i + 1 < branches.len() || otherwise.is_some() {
                        escapes.extend(self.jump()?);
                        self.here(exit);
                    } else {
                        escapes.extend(exit);
                    }
                }
                if let Some(body) = otherwise {
                    self.scoped(body)?;
                }
                self.here(escapes);
            }
            Statement::NumericFor(name, start, end, step, body) => {
                self.enter_scope(true);
                let base = self.f().next;
                for e in [start, end] {
                    let mut value = self.expr(e)?;
                    self.next_reg(&mut value)?;
                }
                let mut step = if let Some(step) = step {
                    self.expr(step)?
                } else {
                    E::num(1f32.to_bits())
                };
                self.next_reg(&mut step)?;
                for hidden in [b"(for index)".as_slice(), b"(for limit)", b"(for step)"] {
                    self.declare(hidden)?;
                }
                let prep = self.abx(op::FORPREP, base, 65534)?;
                self.enter_scope(false);
                self.declare(name)?;
                self.reserve(1)?;
                self.scoped(body)?;
                self.leave_scope()?;
                self.here(vec![prep]);
                let end = self.abx(op::FORLOOP, base, 65534)?;
                self.patch(vec![end], prep + 1)?;
                self.leave_scope()?;
            }
            Statement::GenericFor(names, values, body) => {
                self.enter_scope(true);
                let base = self.f().next;
                let last = self.explist(values)?;
                self.adjust(3, values.len(), last)?;
                let next = self.f().next;
                self.reserve(3)?;
                self.f().next = next;
                for hidden in [
                    b"(for generator)".as_slice(),
                    b"(for state)",
                    b"(for control)",
                ] {
                    self.declare(hidden)?;
                }
                let prep = self.jump()?;
                let start = self.pc();
                self.enter_scope(false);
                for name in names {
                    self.declare(name)?;
                }
                self.reserve(names.len())?;
                self.scoped(body)?;
                self.leave_scope()?;
                self.here(prep);
                self.abc(op::TFORLOOP, base, 0, names.len())?;
                let back = self.jump()?;
                self.patch(back, start)?;
                self.leave_scope()?;
            }
        }
        Ok(())
    }
}
fn int2fb(mut x: usize) -> usize {
    let mut e = 0;
    while x >= 16 {
        x = (x + 1) >> 1;
        e += 1;
    }
    if x < 8 { x } else { ((e + 1) << 3) | (x - 8) }
}
fn function_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Name(n) => Some(String::from_utf8_lossy(n).into_owned()),
        Expr::Index(base, key) => {
            if let Expr::String(key) = key.as_ref() {
                Some(format!(
                    "{}.{}",
                    function_name(base)?,
                    String::from_utf8_lossy(key)
                ))
            } else if let Expr::HashName(key) = key.as_ref() {
                Some(format!(
                    "{}.@{}",
                    function_name(base)?,
                    String::from_utf8_lossy(key)
                ))
            } else {
                None
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instruction_fields_reject_overflow_without_changing_code() {
        let mut engine = Engine {
            frames: vec![F::new(0, true, None)],
            identity: "test.lua".into(),
            target: Target::Pc,
        };
        for op in [op::RETURN, op::LOADNIL, op::CALL, op::SETLIST, op::VARARG] {
            assert!(engine.abc(op, 0, 256, 0).is_err());
        }
        assert!(engine.abc(op::ADD, 0, 256, 0).is_ok());
        assert_eq!(Instruction(engine.f().code[0]).opcode(), op::ADD_BK);
        assert!(engine.abx(op::LOADK, 256, 0).is_err());
        assert!(engine.abx(op::LOADK, 0, 0x20000).is_err());
        let before = engine.f().code.clone();
        assert!(engine.set_a(0, 256).is_err());
        assert!(engine.set_b(0, 256).is_err());
        assert!(engine.set_c(0, 512).is_err());
        assert_eq!(engine.f().code, before);
    }
}
