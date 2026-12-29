//! Flat, private test memory. A write counts even if the old byte is restored.
use crate::cpukind::CpuKind;
use anyhow::{ensure, Result};
use emu6800::cpu::{Machine, RegisterFile};
use emu6809::{
    cpu::{Context, Pins, Regs},
    emucore::{
        mem::{MemResult, MemoryIO},
        sha1::{Digest, Sha1},
    },
};
use std::collections::BTreeMap;

pub(super) struct Bus {
    pub bytes: Vec<u8>,
    pub writes: BTreeMap<u16, u16>,
    pc: u16,
}

impl MemoryIO for &mut Bus {
    fn inspect_byte(&self, a: usize) -> MemResult<u8> {
        Ok(self.bytes[a & 0xffff])
    }
    fn inspect_word(&self, a: usize) -> MemResult<u16> {
        Ok(u16::from_be_bytes([
            self.inspect_byte(a)?,
            self.inspect_byte(a.wrapping_add(1))?,
        ]))
    }
    fn load_byte(&mut self, a: usize) -> MemResult<u8> {
        self.inspect_byte(a)
    }
    fn load_word(&mut self, a: usize) -> MemResult<u16> {
        self.inspect_word(a)
    }
    fn store_byte(&mut self, a: usize, v: u8) -> MemResult<()> {
        self.writes.entry(a as u16).or_insert(self.pc);
        self.bytes[a & 0xffff] = v;
        Ok(())
    }
    fn store_word(&mut self, a: usize, v: u16) -> MemResult<()> {
        self.store_bytes(a, &v.to_be_bytes())
    }
    fn upload(&mut self, a: usize, data: &[u8]) -> MemResult<()> {
        self.store_bytes(a, data)
    }
    fn get_range(&self) -> std::ops::Range<usize> {
        0..65536
    }
    fn update_sha1(&self, d: &mut Sha1) {
        d.update(&self.bytes)
    }
}

pub(super) struct Execution {
    pub regs: Regs,
    pub bus: Bus,
    pub cycles: usize,
    pub profile: Option<BTreeMap<u16, super::profile::Sample>>,
    pub stack_used: usize,
    pub trace: Vec<(u16, usize)>,
}

impl Execution {
    pub fn new(image: &[u8]) -> Self {
        let mut bytes = vec![0; 65536];
        let len = image.len().min(bytes.len());
        bytes[..len].copy_from_slice(&image[..len]);
        Self {
            regs: Regs {
                s: 0xbfff,
                ..Default::default()
            },
            bus: Bus {
                bytes,
                writes: BTreeMap::new(),
                pc: 0,
            },
            cycles: 0,
            profile: None,
            stack_used: 0,
            trace: Vec::new(),
        }
    }

    pub fn call(&mut self, cpu: CpuKind, entry: u16, trace: bool) -> Result<()> {
        const RETURN: u16 = 0xdead;
        let sp = self.regs.s;
        ensure!(sp >= 2, "Insufficient stack space for return address");
        // The 6800 SP points at the next free byte, the 6809 S at the top byte.
        let slot = usize::from(sp - 2) + usize::from(cpu == CpuKind::Cpu6800);
        self.bus.bytes[slot..slot + 2].copy_from_slice(&RETURN.to_be_bytes());
        self.regs.s -= 2;
        self.regs.pc = entry;
        let mut pins = Pins::default();
        for _ in 0..100_000 {
            let pc = self.regs.pc;
            let page = self.regs.dp;
            self.bus.pc = pc;
            let cost = if cpu == CpuKind::Cpu6809 {
                let mut bus = &mut self.bus;
                let mut context = Context::new(&mut bus, &mut self.regs, &mut pins)?;
                context.step()?;
                context.cycles
            } else {
                self.step_6800()?
            };
            self.cycles += cost;
            if let Some(profile) = &mut self.profile {
                profile.entry(pc).or_default().record(cost, page);
            }
            self.stack_used = self
                .stack_used
                .max(usize::from(sp.saturating_sub(self.regs.s)).saturating_sub(2));
            if trace && self.trace.len() < 4096 {
                self.trace.push((pc, cost));
            }
            if self.regs.pc == RETURN && self.regs.s == sp {
                return Ok(());
            }
        }
        anyhow::bail!(
            "Routine did not return within 100000 instructions at ${:04X}",
            self.regs.pc
        )
    }

    fn step_6800(&mut self) -> Result<usize> {
        let r = &mut self.regs;
        let regs = RegisterFile {
            a: r.a,
            b: r.b,
            x: r.x,
            sp: r.s,
            pc: r.pc,
            flags: emu6800::cpu_core::StatusReg::from_bits_truncate(r.flags.bits()),
        };
        let mut machine = Machine::new(&mut self.bus, regs);
        machine.step().map_err(|e| anyhow::anyhow!("{e:?}"))?;
        let m = machine.regs;
        r.a = m.a;
        r.b = m.b;
        r.x = m.x;
        r.s = m.sp;
        r.pc = m.pc;
        r.flags = emu6809::cpu::Flags::new(m.flags.bits());
        Ok(machine.cycle)
    }
}
