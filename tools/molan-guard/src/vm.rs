//! 自研字节码虚拟机：把关键逻辑（签名/校验/解密参数推导）编成自定义指令集，
//! 运行时由这个小解释器执行，静态分析只能看到一串字节数组。
//!
//! 指令集故意做得小、且没有反射/系统调用，避免变成通用逃逸口子：
//! 只有 32 位整数栈、局部变量、条件跳转和一段输入/输出缓冲。

/// 一条指令 = 1 字节操作码 + 4 字节立即数（小端）。
pub const OP_LEN: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Op {
    /// 压入立即数
    Push = 0x01,
    /// 丢弃栈顶
    Drop = 0x02,
    /// 复制栈顶
    Dup = 0x03,
    /// 交换栈顶两个
    Swap = 0x04,
    Add = 0x05,
    Sub = 0x06,
    Mul = 0x07,
    Xor = 0x08,
    And = 0x09,
    Or = 0x0A,
    Shl = 0x0B,
    Shr = 0x0C,
    /// 循环左移，立即数是位数
    Rotl = 0x0D,
    /// 取模，立即数为 0 时跳过
    Mod = 0x0E,
    /// 压入局部变量 [imm]
    Load = 0x0F,
    /// 弹出并写入局部变量 [imm]
    Store = 0x10,
    /// 压入输入缓冲第 imm 个字节（越界给 0）
    In = 0x11,
    /// 弹出并写入输出缓冲第 imm 个字节
    Out = 0x12,
    /// 弹出索引 i，压入 input[i]（越界给 0）
    InIdx = 0x17,
    /// 压入输入缓冲长度
    InLen = 0x18,
    /// 弹出，为 0 则跳到 imm
    Jz = 0x13,
    /// 无条件跳到 imm
    Jmp = 0x14,
    /// 弹出两个，相等压 1，否则压 0
    Eq = 0x15,
    /// 弹出两个，a < b 压 1
    Lt = 0x16,
    Halt = 0xFF,
}

impl Op {
    pub fn from_u8(v: u8) -> Option<Op> {
        use Op::*;
        Some(match v {
            0x01 => Push,
            0x02 => Drop,
            0x03 => Dup,
            0x04 => Swap,
            0x05 => Add,
            0x06 => Sub,
            0x07 => Mul,
            0x08 => Xor,
            0x09 => And,
            0x0A => Or,
            0x0B => Shl,
            0x0C => Shr,
            0x0D => Rotl,
            0x0E => Mod,
            0x0F => Load,
            0x10 => Store,
            0x11 => In,
            0x12 => Out,
            0x17 => InIdx,
            0x18 => InLen,
            0x13 => Jz,
            0x14 => Jmp,
            0x15 => Eq,
            0x16 => Lt,
            0xFF => Halt,
            _ => return None,
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum VmError {
    /// 程序长度不是 5 的整数倍
    BadLength,
    /// 遇到未定义的操作码
    BadOpcode(u8),
    /// 跳转跑到程序外
    BadJump(usize),
    /// 栈空
    StackUnderflow,
    /// 执行步数超限（死循环保护）
    StepLimit,
    /// 没有 Halt 就跑到头
    NoHalt,
    /// 输出缓冲太小
    OutOfRange(usize),
}

/// 虚拟机执行结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VmOut {
    pub out: Vec<u8>,
    /// 实际执行的指令条数，便于做耗时/复杂度断言
    pub steps: u32,
}

/// 解释执行一段字节码。
///
/// - `locals` 是局部变量槽位数（上限 64）
/// - `out_len` 是输出缓冲长度
pub fn run(prog: &[u8], input: &[u8], locals: usize, out_len: usize) -> Result<VmOut, VmError> {
    if prog.is_empty() || prog.len() % OP_LEN != 0 {
        return Err(VmError::BadLength);
    }
    let mut stack: Vec<u32> = Vec::with_capacity(16);
    let mut vars = vec![0u32; locals.min(64)];
    let mut out = vec![0u8; out_len];
    let mut pc = 0usize;
    let mut steps = 0u32;
    let max_steps = 1_000_000u32;

    loop {
        steps += 1;
        if steps > max_steps {
            return Err(VmError::StepLimit);
        }
        if pc + OP_LEN > prog.len() {
            return Err(VmError::NoHalt);
        }
        let opcode = prog[pc];
        let imm = u32::from_le_bytes([prog[pc + 1], prog[pc + 2], prog[pc + 3], prog[pc + 4]]);
        pc += OP_LEN;
        let op = Op::from_u8(opcode).ok_or(VmError::BadOpcode(opcode))?;

        macro_rules! pop {
            () => {
                stack.pop().ok_or(VmError::StackUnderflow)?
            };
        }

        match op {
            Op::Push => stack.push(imm),
            Op::Drop => {
                pop!();
            }
            Op::Dup => {
                let v = *stack.last().ok_or(VmError::StackUnderflow)?;
                stack.push(v);
            }
            Op::Swap => {
                let n = stack.len();
                if n < 2 {
                    return Err(VmError::StackUnderflow);
                }
                stack.swap(n - 1, n - 2);
            }
            Op::Add => {
                let b = pop!();
                let a = pop!();
                stack.push(a.wrapping_add(b));
            }
            Op::Sub => {
                let b = pop!();
                let a = pop!();
                stack.push(a.wrapping_sub(b));
            }
            Op::Mul => {
                let b = pop!();
                let a = pop!();
                stack.push(a.wrapping_mul(b));
            }
            Op::Xor => {
                let b = pop!();
                let a = pop!();
                stack.push(a ^ b);
            }
            Op::And => {
                let b = pop!();
                let a = pop!();
                stack.push(a & b);
            }
            Op::Or => {
                let b = pop!();
                let a = pop!();
                stack.push(a | b);
            }
            Op::Shl => {
                let b = pop!();
                let a = pop!();
                stack.push(a.wrapping_shl(b & 31));
            }
            Op::Shr => {
                let b = pop!();
                let a = pop!();
                stack.push(a.wrapping_shr(b & 31));
            }
            Op::Rotl => {
                let v = pop!();
                let n = imm & 31;
                stack.push(v.rotate_left(n));
            }
            Op::Mod => {
                let b = pop!();
                let a = pop!();
                // 除零按 0 处理，不 panic（这类输入一定是被构造过的）
                stack.push(if b == 0 { 0 } else { a % b });
            }
            Op::Load => {
                let i = imm as usize;
                if i >= vars.len() {
                    return Err(VmError::OutOfRange(i));
                }
                stack.push(vars[i]);
            }
            Op::Store => {
                let i = imm as usize;
                if i >= vars.len() {
                    return Err(VmError::OutOfRange(i));
                }
                vars[i] = pop!();
            }
            Op::In => {
                let i = imm as usize;
                stack.push(*input.get(i).unwrap_or(&0) as u32);
            }
            Op::Out => {
                let i = imm as usize;
                if i >= out.len() {
                    return Err(VmError::OutOfRange(i));
                }
                out[i] = pop!() as u8;
            }
            Op::InIdx => {
                let i = pop!() as usize;
                stack.push(*input.get(i).unwrap_or(&0) as u32);
            }
            Op::InLen => stack.push(input.len() as u32),
            Op::Jz => {
                let v = pop!();
                if v == 0 {
                    if imm as usize > prog.len() {
                        return Err(VmError::BadJump(imm as usize));
                    }
                    pc = imm as usize;
                }
            }
            Op::Jmp => {
                if imm as usize > prog.len() {
                    return Err(VmError::BadJump(imm as usize));
                }
                pc = imm as usize;
            }
            Op::Eq => {
                let b = pop!();
                let a = pop!();
                stack.push(if a == b { 1 } else { 0 });
            }
            Op::Lt => {
                let b = pop!();
                let a = pop!();
                stack.push(if a < b { 1 } else { 0 });
            }
            Op::Halt => return Ok(VmOut { out, steps }),
        }
    }
}

/// 极简汇编器：把 `(Op, imm)` 序列编成字节码，同时回填跳转标签。
#[derive(Default)]
pub struct Asm {
    code: Vec<u8>,
    labels: Vec<(String, usize)>,
    patches: Vec<(usize, String)>,
}

impl Asm {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn label(&mut self, name: &str) -> &mut Self {
        self.labels.push((name.to_string(), self.code.len()));
        self
    }

    pub fn op(&mut self, op: Op, imm: u32) -> &mut Self {
        self.code.push(op as u8);
        self.code.extend_from_slice(&imm.to_le_bytes());
        self
    }

    /// 跳到标签：先占位，`build()` 时回填。
    pub fn jump(&mut self, op: Op, target: &str) -> &mut Self {
        self.patches.push((self.code.len(), target.to_string()));
        self.code.push(op as u8);
        self.code.extend_from_slice(&0u32.to_le_bytes());
        self
    }

    pub fn build(mut self) -> Result<Vec<u8>, String> {
        for (at, name) in std::mem::take(&mut self.patches) {
            let addr = self
                .labels
                .iter()
                .find(|(n, _)| n == &name)
                .map(|(_, a)| *a)
                .ok_or_else(|| format!("未知标签 {name}"))?;
            self.code[at + 1..at + 5].copy_from_slice(&(addr as u32).to_le_bytes());
        }
        Ok(self.code)
    }
}

/// 程序里会被「保护」的那段算法：把输入字节拌成一个 32 位摘要。
/// 原生实现放在这里，作为虚拟机版本的对照基准（测试里两边必须相等）。
pub fn native_digest(input: &[u8]) -> u32 {
    let mut acc: u32 = 0x9E37_79B9;
    for &b in input {
        acc ^= b as u32;
        acc = acc.rotate_left(5).wrapping_mul(0x85EB_CA6B);
        acc = acc.wrapping_add(0x27D4_EB2F);
    }
    acc
}

/// 把 `native_digest` 手工编成的字节码。
///
/// 等价的高级写法（局部变量 v0 = acc, v1 = i）：
/// ```text
/// v0 = 0x9E3779B9
/// v1 = 0
/// loop:
///   if v1 >= len: goto done
///   v0 ^= In[v1]
///   v0 = rotl(v0, 5) * 0x85EBCA6B + 0x27D4EB2F
///   v1 += 1
///   goto loop
/// done:
///   Out[0..4] = v0
///   Halt
/// ```
pub fn build_digest_program() -> Vec<u8> {
    use Op::*;
    let mut a = Asm::new();
    // v0 = 0x9E3779B9, v1 = 0
    a.op(Push, 0x9E37_79B9).op(Store, 0);
    a.op(Push, 0).op(Store, 1);
    a.label("loop");
    // if !(v1 < len(input)) goto done
    a.op(Load, 1).op(InLen, 0).op(Lt, 0);
    a.jump(Jz, "done");
    // v0 ^= input[v1]
    a.op(Load, 0).op(Load, 1).op(InIdx, 0).op(Xor, 0).op(Store, 0);
    // v0 = rotl(v0, 5) * 0x85EBCA6B + 0x27D4EB2F
    a.op(Load, 0).op(Rotl, 5).op(Push, 0x85EB_CA6B).op(Mul, 0).op(Store, 0);
    a.op(Load, 0).op(Push, 0x27D4_EB2F).op(Add, 0).op(Store, 0);
    // v1 += 1
    a.op(Load, 1).op(Push, 1).op(Add, 0).op(Store, 1);
    a.jump(Jmp, "loop");
    a.label("done");
    // 输出 4 字节小端
    a.op(Load, 0).op(Out, 0);
    a.op(Load, 0).op(Push, 8).op(Shr, 0).op(Out, 1);
    a.op(Load, 0).op(Push, 16).op(Shr, 0).op(Out, 2);
    a.op(Load, 0).op(Push, 24).op(Shr, 0).op(Out, 3);
    a.op(Halt, 0);
    a.build().expect("标签都定义了")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 虚拟机摘要与原生一致() {
        let prog = build_digest_program();
        for case in [
            &b""[..],
            b"a",
            b"molan",
            b"0123456789abcdef",
            &[0u8, 255, 17, 0, 3][..],
        ] {
            let r = run(&prog, case, 2, 4).expect("跑通");
            let got = u32::from_le_bytes([r.out[0], r.out[1], r.out[2], r.out[3]]);
            assert_eq!(got, native_digest(case), "输入 {case:?} 不一致");
        }
    }

    #[test]
    fn 未定义操作码报错而不是崩溃() {
        assert_eq!(run(&[0x7F, 0, 0, 0, 0], b"", 1, 1), Err(VmError::BadOpcode(0x7F)));
        assert_eq!(run(&[0x01, 0], b"", 1, 1), Err(VmError::BadLength));
        assert_eq!(run(&[], b"", 1, 1), Err(VmError::BadLength));
    }

    #[test]
    fn 越界读写返回错误() {
        use Op::*;
        let mut a = Asm::new();
        a.op(Push, 0).op(InIdx, 0).op(Out, 9).op(Halt, 0);
        let prog = a.build().unwrap();
        assert_eq!(run(&prog, b"x", 1, 4), Err(VmError::OutOfRange(9)));
    }

    #[test]
    fn 跳转越界被拦下() {
        use Op::*;
        let mut a = Asm::new();
        a.op(Jmp, 10_000).op(Halt, 0);
        let prog = a.build().unwrap();
        assert!(matches!(run(&prog, b"", 1, 1), Err(VmError::BadJump(_))));
    }

    #[test]
    fn 死循环有步数上限() {
        use Op::*;
        let mut a = Asm::new();
        a.label("spin").jump(Jmp, "spin");
        let prog = a.build().unwrap();
        assert_eq!(run(&prog, b"", 1, 1), Err(VmError::StepLimit));
    }

    #[test]
    fn 栈下溢应报错() {
        use Op::*;
        let mut a = Asm::new();
        a.op(Add, 0).op(Halt, 0);
        let prog = a.build().unwrap();
        assert_eq!(run(&prog, b"", 1, 1), Err(VmError::StackUnderflow));
    }
}
