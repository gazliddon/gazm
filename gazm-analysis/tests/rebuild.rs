use gazm::{assembler::Assembler, cpukind::CpuKind, opts::Opts};
use gazm_analysis::{Project, HARDWARE};

fn rebuild(source: &str, bytes: &[u8]) {
    let path = std::env::temp_dir().join(format!(
        "analysis_{}_{:?}.gazm",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::write(&path, source).unwrap();
    let mut asm = Assembler::new(Opts {
        project_file: path.clone(),
        assemble_dir: Some(std::env::temp_dir()),
        cpu: CpuKind::Cpu6502,
        ..Default::default()
    })
    .unwrap();
    let result = asm.assemble();
    std::fs::remove_file(path).unwrap();
    assert!(result.is_ok(), "{result:?}\n{source}");
    assert_eq!(
        asm.get_binary().get_bytes(0x1000, bytes.len()).unwrap(),
        bytes
    );
}

#[test]
fn hw_equates() {
    rebuild(
        &format!("{HARDWARE}\n org $1000\n lda CIA1_PRA\n sta VIC_BORDER\n sta SID_MODE_VOLUME\n"),
        &[0xad, 0, 0xdc, 0x8d, 0x20, 0xd0, 0x8d, 0x18, 0xd4],
    );
}
#[test]
fn known_calls_data_and_indirection() {
    let p:Project=toml::from_str("entries=[0x1000]\nio_visible=true\n[names]\nrender=0x1013\n[[tables]]\nname='palette'\nstart=0x1010\nlength=3").unwrap();
    let bytes = [
        0x20, 0x13, 0x10, 0xb1, 0xfb, 0x85, 2, 0xad, 0x12, 0xd0, 0x8d, 0x12, 0xd0, 0x6c, 0xff,
        0x20, 1, 2, 3, 0xbd, 0x10, 0x10, 0x8d, 0x20, 0xd0, 0x60,
    ];
    let a = p.analyze(0x1000, &bytes).unwrap();
    for term in [
        "jsr render",
        "lda (ptr_00fb),y",
        "sta <zp_0002",
        "lda VIC_RASTER",
        "sta VIC_RASTER_COMPARE",
        "lda palette,x",
        "sta VIC_BORDER",
    ] {
        assert!(a.source.contains(term), "{term}\n{}", a.source)
    }
    assert_eq!(a.blocks.len(), 3);
    assert!(!a.code.contains_key(&0x1010));
    assert!(a.review.iter().any(|s| s.contains("indirect jump")));
    rebuild(&a.source, &bytes);
}
#[test]
fn conservative() {
    let sample: Project =
        toml::from_str(include_str!("../projects/dropzone/project.toml")).unwrap();
    assert!(sample.references[0].terms.contains_key("strata_bomb"));
    let mut p = Project::default();
    let bytes = [0xad, 0x20, 0xd0, 0x8d, 0, 0x10, 0xd0, 0xf8, 0x60, 0xea];
    let data = p.analyze(0x1000, &bytes).unwrap();
    assert!(data.code.is_empty());
    p.entries.push(0x1000);
    let a = p.analyze(0x1000, &bytes).unwrap();
    assert!(a.review.iter().any(|s| s.contains("write into code")));
    assert!(!a.source.contains("VIC_BORDER"));
    assert_eq!(a.code.len(), 4);
    rebuild(&a.source, &bytes);
}

#[test]
fn auto_locals_respect_user_scope() {
    let mut p = Project {
        entries: vec![0x1000],
        ..Default::default()
    };
    let bytes = [0xa2, 3, 0xca, 0xd0, 0xfd, 0xf0, 1, 0xea, 0x60];
    let a = p.analyze(0x1000, &bytes).unwrap();
    assert!(a.source.contains("bne !loop_1002"));
    assert!(a.source.contains("beq !skip_1008"));
    rebuild(&a.source, &bytes);
    p.names.insert("split".into(), 0x1003);
    let a = p.analyze(0x1000, &bytes).unwrap();
    assert_eq!(a.names[&0x1002], "loc_1002");
    rebuild(&a.source, &bytes);
}

#[test]
fn external_data_keeps_next_address() {
    let mut p: Project = toml::from_str(
        "entries=[0x1004]\n[[tables]]\nname='shots'\nstart=0x1000\nlength=4\nincbin=true",
    )
    .unwrap();
    let bytes = [0, 1, 2, 3, 0x60];
    let a = p.analyze(0x1000, &bytes).unwrap();
    assert!(a.source.contains("shots:\n    incbin \"shots.bin\""));
    assert!(a.code.contains_key(&0x1004));
    p.names.insert("inside".into(), 0x1002);
    assert!(p
        .analyze(0x1000, &bytes)
        .unwrap()
        .source
        .contains("inside equ $1002"));
    p.comments.push(gazm_analysis::Comment {
        address: 0x1002,
        text: "inside".into(),
    });
    assert!(p.analyze(0x1000, &bytes).is_err());
}

#[test]
fn immediate_names_are_site_specific() {
    let mut p: Project = toml::from_str(
        "entries=[0x1000]\n[[constants]]\nname='STATE_PLAY'\nvalue=1\nsites=[0x1000]",
    )
    .unwrap();
    let bytes = [0xc9, 1, 0xa9, 1, 0xa5, 1, 0x60];
    let a = p.analyze(0x1000, &bytes).unwrap();
    assert!(a.source.contains("cmp #STATE_PLAY"));
    assert!(a.source.contains("lda #$01"));
    rebuild(&a.source, &bytes);
    for sites in [vec![], vec![0x1001], vec![0x1004], vec![0x1000, 0x1000]] {
        p.constants[0].sites = sites;
        assert!(p.analyze(0x1000, &bytes).is_err());
    }
    p.constants[0].sites = vec![0x1000];
    p.constants[0].value = 2;
    assert!(p.analyze(0x1000, &bytes).is_err());
    p.constants[0].value = 1;
    p.names.insert("state_play".into(), 0x1000);
    assert!(p.analyze(0x1000, &bytes).is_err());
}

#[test]
fn follows_declared_vectors_only_in_code() {
    for (one, two) in [(0x2000u16, 0x2001u16), (0x2001, 0x2000)] {
        let mut bytes = vec![];
        for addr in [one, two] {
            bytes.extend([
                0xa9,
                if addr == 0x2000 { 12 } else { 16 },
                0x8d,
                addr as u8,
                0x20,
            ]);
        }
        bytes.extend([0x60, 0xea, 0x40]);
        let mut p = Project {
            entries: vec![0x1000],
            ..Default::default()
        };
        assert!(!p
            .analyze(0x1000, &bytes)
            .unwrap()
            .code
            .contains_key(&0x100c));
        p.dynamic_vectors.insert(0x2000);
        let a = p.analyze(0x1000, &bytes).unwrap();
        assert!(a.code.contains_key(&0x100c));
        assert!(a.source.contains("lda #sub_100c >> 8"));
        assert!(a.source.contains("lda #sub_100c & $ff"));
        assert_eq!(a.refs[&0x100c].len(), 2);
        rebuild(&a.source, &bytes);
        p.entries = vec![0x100a];
        assert!(!p
            .analyze(0x1000, &bytes)
            .unwrap()
            .code
            .contains_key(&0x100c));
    }
}

#[test]
fn vector_targets_respect_data_and_conflicting_metadata() {
    let image = [
        0xa9, 0x0b, 0x8d, 0x18, 0xa9, 0xa9, 0x10, 0x8d, 0x19, 0xa9, 0x60, 0x40,
    ];
    let mut p:Project=toml::from_str("entries=[0x1000]\ndynamic_vectors=[0xa918]\n[[tables]]\nname='data'\nstart=0x100b\nlength=1").unwrap();
    let blocked = p.analyze(0x1000, &image).unwrap();
    assert!(!blocked.code.contains_key(&0x100b));
    assert!(blocked.vector_operands.is_empty());
    p.tables.clear();
    p.constants.push(gazm_analysis::Constant {
        name: "LO_BYTE".into(),
        value: 11,
        sites: vec![0x1000],
    });
    assert!(p.analyze(0x1000, &image).is_err());
    p.constants.clear();
    p.dynamic_vectors = [0xa9ff].into();
    let mut crossing = image;
    crossing[3] = 0xff;
    crossing[8] = 0;
    crossing[9] = 0xaa;
    assert!(p
        .analyze(0x1000, &crossing)
        .unwrap()
        .vector_operands
        .is_empty());
}

#[test]
fn scoped_labels_and_reviewed_headers() {
    let cfg="entries=[0x1000,0x1005]\n[names]\nfirst_pass=4096\nsecond_pass=4101\n[[locals]]\nscope=4096\naddress=4097\nname='again'\n[[locals]]\nscope=4101\naddress=4102\nname='again'\n[[routines]]\naddress=4096\nsummary='Count down'\ninputs='X'\noutputs='X = 0'\nalters='X, N, Z'";
    let bytes = [0xea, 0xca, 0xd0, 0xfd, 0x60, 0xea, 0x88, 0xd0, 0xfd, 0x60];
    let analyze = |s: &str| {
        toml::from_str::<Project>(s)
            .unwrap()
            .analyze(0x1000, &bytes)
    };
    let a = analyze(cfg).unwrap();
    assert_eq!(a.source.matches("!again:").count(), 2);
    assert!(a.source.contains("; Alters   X, N, Z"));
    rebuild(&a.source, &bytes);
    for bad in [
        cfg.replace("scope=4101", "scope=4096"),
        cfg.replace("again", "bad.name"),
        cfg.replace("'Count down'", r#""bad\ncode""#),
        cfg.replace("address=4096", "address=4097"),
    ] {
        assert!(analyze(&bad).is_err())
    }
}
#[test]
fn named_stub_and_register_evidence() {
    use gazm_analysis::{
        research::summarize,
        research6502::{effects, graph},
    };
    let p:Project=toml::from_str("entries=[4096]\n[names]\ncopy_cell=4102\n[[jump_tables]]\nname='stubs'\nstart=4096\nlength=6").unwrap();
    let bytes = [0x4c, 6, 16, 0x4c, 6, 16, 0xb9, 0, 32, 0x85, 5, 0x60];
    let a = p.analyze(4096, &bytes).unwrap();
    assert_eq!(a.names[&4099], "copy_cell_stub");
    let g = graph(&a);
    let e = effects(&a, &g, &summarize(&g, 4099, 32));
    assert!(e.registers_read.contains(&'Y') && e.registers_written.contains(&'A'));
    assert_eq!((e.memory_reads.len(), e.memory_writes.len()), (1, 1));
    rebuild(&a.source, &bytes);
}

#[test]
fn uninitialised_ram_keeps_gaps_and_zero_page_addresses() {
    let bytes = [0xa5, 0x43, 0x85, 0x46, 0x85, 1, 0x60];
    let cfg="entries=[4096]\n[names]\nfirst_byte=67\n[[ram]]\nstart=67\nlength=4\ndescription='Scratch'";
    let analyze = |text: &str| {
        toml::from_str::<Project>(text)
            .unwrap()
            .analyze(4096, &bytes)
    };
    let a = analyze(cfg).unwrap();
    assert!(a.source.contains("CPU_PORT equ $0001"));
    assert!(a.source.contains("org $0043\nfirst_byte:"));
    assert!(a.source.contains("rmb 1\n    rmb 2\nzp_0046:"));
    assert!(!a.source.contains("first_byte equ"));
    rebuild(&a.source, &bytes);
    for start in [1, 4095, 65535] {
        assert!(analyze(&cfg.replace("start=67", &format!("start={start}"))).is_err());
    }
    assert!(analyze(&format!(
        "{cfg}\n[[ram]]\nstart=69\nlength=1\ndescription='Overlap'"
    ))
    .is_err());
}

#[test]
fn colour_ram_has_one_base_and_preserves_explicit_aliases() {
    let bytes = [0x99, 0xc7, 0xd8, 0x8d, 0x20, 0xdb, 0x60];
    let cfg="entries=[4096]\nio_visible=true\n[names]\nindicator=0xdb20\n[[ram]]\nname='COLOR_RAM'\nstart=0xd800\nlength=1024\ndescription='Colour cells'";
    let analyze = |text: &str| {
        toml::from_str::<Project>(text)
            .unwrap()
            .analyze(4096, &bytes)
    };
    let a = analyze(cfg).unwrap();
    assert!(!a.source.contains("rmb "));
    assert!(a.source.contains("COLOR_RAM equ $d800"));
    assert!(a.source.contains("sta COLOR_RAM + $0c7,y"));
    assert!(a.source.contains("indicator equ COLOR_RAM + $320"));
    assert!(!a.source.contains("table_d8c7"));
    rebuild(&a.source, &bytes);
    assert!(analyze(&cfg.replace("1024", "1025")).is_err());
}

#[test]
fn pointer_pair_and_reviewed_screen_coordinates() {
    let cfg = r#"entries=[4096]
[[ram]]
start=78
length=3
description="Pointers"
[[ram]]
name="cells"
start=8192
length=1024
description="Display"
[[grids]]
region="cells"
width_name="WIDTH"
width=40
rows=25
counts=[0x1000]
before_row=[0x1002]
linear=[0x1008]
last_indices=[0x100b]"#;
    let bytes = [
        0xa0, 200, 0x99, 199, 32, 0x99, 199, 32, 0x99, 0, 33, 0xa0, 39, 0xb1, 78, 0x85, 79, 0x60,
    ];
    let analyze = |text: &str| {
        toml::from_str::<Project>(text)
            .unwrap()
            .analyze(4096, &bytes)
    };
    let a = analyze(cfg).unwrap();
    for pattern in [
        "cells:",
        "rmb 1024",
        "ldy #5 * WIDTH",
        "sta cells + 5 * WIDTH - 1,y",
        "sta cells + 4 * WIDTH + 39,y",
        "sta cells + $100,y",
        "ldy #WIDTH - 1",
        "rmb 2\n    rmb 1",
        "sta <ptr_004e + 1",
    ] {
        assert!(
            a.source.contains(pattern),
            "{pattern} missing in {}",
            a.source
        );
    }
    rebuild(&a.source, &bytes);
    for bad in [
        cfg.replace("width=40", "width=0"),
        cfg.replace("rows=25", "rows=26"),
        cfg.replace("0x1002", "0x1008"),
        cfg.replace("0x1000", "0x100b"),
    ] {
        assert!(analyze(&bad).is_err());
    }
}

#[test]
fn shared_ram_keeps_names_outside_reviewed_ranges() {
    let cfg = r#"entries=[4096]
[names]
workspace=0x4a
screen=0x100e
flags=0xf000
[[ram]]
start=0x4a
length=2
description="Scratch"
[[ram]]
name="flags"
start=0xf000
length=4
length_name="COLUMNS"
description="Flags"
[[aliases]]
name="pose_ptr"
address=0x4a
length=2
ranges=[[0x1000,0x1002]]
[[aliases]]
name="glyph_ptr"
address=0x4a
length=2
ranges=[[0x1004,0x1004]]
[[grids]]
region="screen"
width_name="COLUMNS"
width=4
rows=2
"#;
    let mut bytes = vec![
        0xb1, 74, 0x85, 75, 0x91, 74, 0xa5, 74, 0x99, 19, 16, 0xa5, 75, 0x60,
    ];
    bytes.extend([0; 8]);
    let analyze = |text: &str| {
        toml::from_str::<Project>(text)
            .unwrap()
            .analyze(4096, &bytes)
    };
    let a = analyze(cfg).unwrap();
    for pattern in [
        "lda (pose_ptr),y",
        "sta <pose_ptr + 1",
        "sta (glyph_ptr),y",
        "lda <workspace",
        "sta screen + COLUMNS + 1,y",
        "rmb COLUMNS",
    ] {
        assert!(a.source.contains(pattern), "{}", a.source);
    }
    assert_eq!(a.source.matches("COLUMNS equ").count(), 1);
    rebuild(&a.source, &bytes);
    for bad in [
        cfg.replace("0x1004,0x1004", "0x1000,0x1004"),
        cfg.replace("0x1000,0x1002", "0x1001,0x1002"),
        cfg.replace("0x1004,0x1004", "0x1008,0x1008"),
        cfg.replace("length=4", "length=5"),
        cfg.replace("screen=0x100e", "screen=0x100d"),
        cfg.replace("length=2", "length=3")
            .replacen("length=3", "length=2", 1),
    ] {
        assert!(analyze(&bad).is_err(), "{bad}");
    }
}

#[test]
fn shared_block_indices_and_displaced_aliases() {
    let cfg = r#"entries=[4096]
[names]
first_cell=0x300
[[constants]]
name="LAST_INDEX"
value=3
sites=[4096]
[[ram]]
name="cells"
length_name="CAPACITY"
indices=["LAST_INDEX"]
start=0x300
length=4
description="Cells"
[[ram]]
name="marks"
start=0x304
length_name="CAPACITY"
length=4
description="Marks"
[[aliases]]
name="guard"
address=0x303
length=1
relative_to="marks"
ranges=[[4098,4098]]
"#;
    let bytes = [0xa2, 3, 0xbd, 3, 3, 0xad, 3, 3, 0xad, 0, 3, 0x60];
    let run = |text: &str| {
        toml::from_str::<Project>(text)
            .unwrap()
            .analyze(4096, &bytes)
    };
    let a = run(cfg).unwrap();
    for s in [
        "first_cell equ cells",
        "lda guard,x",
        "guard equ marks - 1",
        "lda cells + LAST_INDEX",
        "lda first_cell",
    ] {
        assert!(a.source.contains(s), "{}", a.source);
    }
    assert_eq!(a.source.matches("CAPACITY equ").count(), 1);
    rebuild(&a.source, &bytes);
    assert!(run(&cfg.replace("indices=[\"LAST_INDEX\"]", "indices=[\"UNKNOWN\"]")).is_err());
}

#[test]
fn repeat_keeps_graph_and_rejects_unsafe_sequences() {
    let cfg = r#"entries=[4096]
[[ram]]
name="tiles"
start=0x4000
length=768
description="World"
[[ram]]
name="screen"
start=0x5000
length=120
description="Screen"
[[grids]]
region="tiles"
width_name="STRIDE"
width=256
rows=3
[[grids]]
region="screen"
width_name="WIDTH"
width=40
rows=3
"#;
    let fragment = r#"[[repeats]]
start=4096
count=3
index="row"
bases=["tiles","screen"]
"#;
    let bytes = [
        0xbd, 0, 64, 0x99, 0, 80, 0xbd, 0, 65, 0x99, 40, 80, 0xbd, 0, 66, 0x99, 80, 80, 0x60,
    ];
    let run =
        |text: &str, data: &[u8]| toml::from_str::<Project>(text).unwrap().analyze(4096, data);
    let p: Project = toml::from_str(cfg).unwrap();
    let expanded = run(cfg, &bytes).unwrap();
    assert_eq!(p.repeat_candidates(&expanded)[0].strides, [256, 40]);
    let full = format!("{cfg}{fragment}");
    let a = run(&full, &bytes).unwrap();
    assert_eq!(a.repeat_sites.len(), 6);
    assert_eq!(a.code.len(), expanded.code.len());
    assert!(a.source.contains("lda tiles + row * STRIDE,x"));
    assert!(a.source.contains("sta screen + row * WIDTH,y"));
    rebuild(&a.source, &bytes);
    for bad in [
        full.replace("count=3", "count=4"),
        format!("{full}[[comments]]\naddress=4102\ntext='Important'"),
        format!("{full}[names]\nother_entry=4102"),
        format!("{full}{fragment}"),
    ] {
        assert!(run(&bad, &bytes).is_err());
    }
    let mut changed = bytes;
    changed[16] += 1;
    assert!(run(&full, &changed).is_err());
}
