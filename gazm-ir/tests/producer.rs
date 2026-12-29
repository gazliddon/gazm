//! This producer links only gazm-ir. No parser, source files or Gazm state.
use gazm_ir::{Context, Error, Failure, Format, Instruction, Op, Program, Statement, Value};

struct Branch(Value);
impl Instruction for Branch {
    type State = ();
    fn size(&self) -> usize {
        2
    }
    fn encode(&self, ctx: &Context<'_>, out: &mut Vec<u8>) -> Result<(), Error> {
        out.push(0x18);
        Format::Relative8.encode(ctx.resolve(self.0)?, ctx.next_pc, out)
    }
}
type Module = Program<u32, Branch>;

#[test]
fn forward_label_and_per_visit_pc() {
    let mut p = Module::default();
    let end = p.label().unwrap();
    p.push(1, Op::Origin(Value::Constant(0x100)));
    p.push(
        2,
        Op::Repeat {
            count: Value::Constant(2),
            index: None,
            body: Box::new([Statement {
                source: 3,
                op: Op::Instruction(Branch(Value::Address(end))),
            }]),
        },
    );
    p.push(4, Op::Label(end));
    p.push(5, Op::Data(Format::WordLe, Box::new([Value::Pc])));
    let layout = p.layout(6).unwrap();
    assert_eq!(layout.end_pc(), 0x106);
    let mut writes = Vec::new();
    layout
        .emit(|source, pc, data| {
            writes.push((source, pc, data.to_vec()));
            Ok(())
        })
        .unwrap();
    assert_eq!(
        writes,
        [
            (3, 0x100, vec![0x18, 2]),
            (3, 0x102, vec![0x18, 0]),
            (5, 0x104, vec![4, 1])
        ]
    );
}

#[test]
fn expansion_and_address_overflow_are_bounded() {
    let mut p = Module::default();
    p.push(
        1,
        Op::Repeat {
            count: Value::Constant(i64::MAX),
            index: None,
            body: Box::new([Statement {
                source: 2,
                op: Op::Reserve {
                    count: Value::Constant(0),
                    width: 1,
                },
            }]),
        },
    );
    assert!(matches!(
        p.layout(100),
        Err(Failure {
            source: 2,
            error: Error::Budget
        })
    ));
    p.body.clear();
    p.push(3, Op::Origin(Value::Constant(1)));
    p.push(
        4,
        Op::Reserve {
            count: Value::Constant(1),
            width: usize::MAX,
        },
    );
    assert!(matches!(
        p.layout(100),
        Err(Failure {
            source: 4,
            error: Error::Overflow
        })
    ));
}

#[test]
fn branch_boundaries_and_missing_labels() {
    for d in [-129, -128, 127, 128] {
        let mut p = Module::default();
        p.push(42, Op::Instruction(Branch(Value::Constant(2 + d))));
        let result = p.layout(1).unwrap().emit(|_, _, _| Ok(()));
        assert_eq!(result.is_ok(), (-128..=127).contains(&d));
    }
    let mut p = Module::default();
    let id = p.label().unwrap();
    p.push(7, Op::Instruction(Branch(Value::Address(id))));
    assert_eq!(
        p.layout(1).unwrap().emit(|_, _, _| Ok(())),
        Err(Failure {
            source: 7,
            error: Error::Undefined(id)
        })
    );
}

#[test]
fn postfix_uses_final_label_addresses_and_rejects_bad_stacks() {
    use gazm_ir::{
        BinaryOp::Sub,
        Term::{Binary, Push},
    };
    let mut p = Module::default();
    let end = p.label().unwrap();
    assert_eq!(p.expression(&[Binary(Sub)]), Err(Error::InvalidExpression));
    assert_eq!(
        p.expression(&[Push(Value::Pc), Push(Value::Pc)]),
        Err(Error::InvalidExpression)
    );
    let distance = p
        .expression(&[Push(Value::Address(end)), Push(Value::Pc), Binary(Sub)])
        .unwrap();
    p.push(1, Op::Origin(Value::Constant(0x200)));
    p.push(2, Op::Data(Format::WordBe, Box::new([distance])));
    p.push(
        3,
        Op::Reserve {
            count: Value::Constant(256),
            width: 1,
        },
    );
    p.push(4, Op::Label(end));
    let mut output = Vec::new();
    p.layout(4)
        .unwrap()
        .emit(|_, _, bytes| {
            output.extend_from_slice(bytes);
            Ok(())
        })
        .unwrap();
    assert_eq!(output, [1, 2]);
}

#[test]
fn duplicate_label_and_encoder_size_drift_are_errors() {
    let mut p = Module::default();
    let label = p.label().unwrap();
    p.push(1, Op::Label(label));
    p.push(2, Op::Label(label));
    assert!(matches!(
        p.layout(2),
        Err(Failure {
            source: 2,
            error: Error::Duplicate(_)
        })
    ));
    struct WrongSize;
    impl Instruction for WrongSize {
        type State = ();
        fn size(&self) -> usize {
            2
        }
        fn encode(&self, _: &Context<'_>, out: &mut Vec<u8>) -> Result<(), Error> {
            out.push(1);
            Ok(())
        }
    }
    let mut p = Program::default();
    p.push(3, Op::Instruction(WrongSize));
    assert_eq!(
        p.layout(1)
            .unwrap()
            .emit(|_, _, _| panic!("invalid bytes reached sink")),
        Err(Failure {
            source: 3,
            error: Error::SizeMismatch
        })
    );
}

#[test]
fn control_flow_charges_only_executed_iterations() {
    let mut p = Module::default();
    p.push(
        1,
        Op::Repeat {
            count: Value::Constant(i64::MAX),
            index: None,
            body: Box::new([Statement {
                source: 2,
                op: Op::Break,
            }]),
        },
    );
    assert_eq!(p.layout(4).unwrap().end_pc(), 0);
    p.push(3, Op::Continue);
    assert!(matches!(
        p.layout(10),
        Err(Failure {
            source: 3,
            error: Error::OutsideLoop
        })
    ));
    p.body.clear();
    p.push(
        4,
        Op::While {
            condition: Value::Constant(1),
            body: Box::default(),
        },
    );
    assert!(matches!(
        p.layout(10),
        Err(Failure {
            source: 4,
            error: Error::Budget
        })
    ));
}
