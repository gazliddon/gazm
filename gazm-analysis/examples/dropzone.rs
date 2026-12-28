//! Extract this specific TDB disk release without writing to the input.
//! Usage: cargo run -p gazm-analysis --example dropzone -- disk.d64 new-directory
use emu6502::cpu::Mos6502;
use emucore::{byteorder::LittleEndian, cpu::Cpu, mem::MemBlock};
use std::{fs, path::PathBuf};

fn sector(disk: &[u8], track: u8, sector: u8) -> Result<&[u8], String> {
    let count = |t| match t {
        1..=17 => 21,
        18..=24 => 19,
        25..=30 => 18,
        _ => 17,
    };
    if !(1..=35).contains(&track) || sector >= count(track) {
        return Err("bad D64 link".into());
    }
    let block = (1..track).map(|t| count(t) as usize).sum::<usize>() + sector as usize;
    disk.get(block * 256..block * 256 + 256)
        .ok_or("short disk".into())
}

fn extract(disk: &[u8]) -> Result<Vec<u8>, String> {
    let dir = sector(disk, 18, 1)?;
    if dir[2] != 0x82 || &dir[5..21] != b"DROP ZONE  [TDB]" {
        return Err("expected DROP ZONE  [TDB]".into());
    }
    let (mut t, mut s) = (dir[3], dir[4]);
    let mut seen = std::collections::HashSet::new();
    let mut prg = vec![];
    while t != 0 {
        if !seen.insert((t, s)) {
            return Err("cyclic sector chain".into());
        }
        let b = sector(disk, t, s)?;
        (t, s) = (b[0], b[1]);
        if t == 0 && s == 0 {
            return Err("bad final block".into());
        }
        prg.extend_from_slice(&b[2..if t == 0 { s as usize + 1 } else { 256 }]);
    }
    if seen.len() != 177
        || prg.len() != 44916
        || !prg.starts_with(&[1, 8, 15, 8, 207, 7, 158, 50, 48, 54, 53])
    {
        return Err("unexpected loader".into());
    }
    Ok(prg)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let prg = extract(&fs::read(args.next().ok_or("missing D64")?)?)?;
    let out = PathBuf::from(args.next().ok_or("missing destination")?);
    let mut cpu = Mos6502::new(MemBlock::<LittleEndian>::new("ram", false, &(0..65536)));
    cpu.bus.data[0x801..][..prg.len() - 2].copy_from_slice(&prg[2..]);
    cpu.r.pc = 0x811;
    for _ in 0..1_000_000 {
        if cpu.r.pc == 0xa8bc {
            break;
        }
        cpu.step().map_err(|s| format!("{s:?}"))?;
    }
    if cpu.r.pc != 0xa8bc || cpu.bus.data[0x80d..0x810] != [0x4c, 0, 0xc0] {
        return Err("unexpected BASIC restart".into());
    }
    eprintln!(
        "BASIC restart after {} instructions",
        cpu.stats().instructions
    );
    // BASIC SYS 2061. Model SETMSG and CHROUT as returning subroutines,
    // then dispatch BRK through the vector installed by the monitor.
    cpu.r.pc = 0x80d;
    for _ in 0..10000 {
        match cpu.r.pc {
            0x820 => break,
            0xff90 | 0xffd2 => {
                let lo = cpu.bus.data[0x100 + cpu.r.s.wrapping_add(1) as usize];
                let hi = cpu.bus.data[0x100 + cpu.r.s.wrapping_add(2) as usize];
                cpu.r.s = cpu.r.s.wrapping_add(2);
                cpu.r.pc = u16::from_le_bytes([lo, hi]).wrapping_add(1);
            }
            0xc05d if cpu.bus.data[0xc05d] == 0 => {
                cpu.r.pc = u16::from_le_bytes([cpu.bus.data[0x316], cpu.bus.data[0x317]]);
                if cpu.r.pc != 0xc05e {
                    return Err("unexpected BRK vector".into());
                }
            }
            _ => {
                cpu.step().map_err(|s| format!("{s:?}"))?;
            }
        }
    }
    if cpu.r.pc != 0x820 || cpu.bus.data[1] != 0x36 {
        return Err("no game entry".into());
    }
    fs::create_dir(&out)?;
    fs::write(out.join("disk.prg"), prg)?;
    fs::write(
        out.join("unpacked-0801-cfff.bin"),
        &cpu.bus.data[0x801..0xd000],
    )?;
    fs::write(out.join("game.bin"), &cpu.bus.data[0x820..0xbf00])?;
    Ok(())
}
