use gazm_analysis::Project;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let project: Project = toml::from_str(&std::fs::read_to_string(
        args.next().ok_or("expected project.toml")?,
    )?)?;
    let image = std::fs::read(
        args.next()
            .ok_or("expected PRG file or raw image with hex origin")?,
    )?;
    let (origin, bytes) = if let Some(hex) = args.next() {
        (
            u16::from_str_radix(hex.trim_start_matches("0x"), 16)?,
            &image[..],
        )
    } else if let [lo, hi, rest @ ..] = &image[..] {
        (u16::from_le_bytes([*lo, *hi]), rest)
    } else {
        return Err("missing PRG header".into());
    };
    if project.entries.is_empty() {
        eprintln!("No entry points set. Preserving the image as data.")
    }
    let a = project.analyze(origin, bytes)?;
    eprintln!("{} instructions, {} blocks", a.code.len(), a.blocks.len());
    for (addr, refs) in &a.refs {
        eprint!("${addr:04x} {}", a.names[addr]);
        for x in refs {
            eprint!("  {:?} @ ${:04x}", x.access, x.from)
        }
        eprintln!();
    }
    for note in a.review {
        eprintln!("Review {note}")
    }
    print!("{}", a.source);
    Ok(())
}
