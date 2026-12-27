#![forbid(unused_imports)]

use std::fmt::Display;
use thiserror::Error;

use crate::{
    error::AstError,
    frontend::{AstNodeKind, BinaryOp, LabelDefinition},
    gazmsymbols::{SymbolError, SymbolTreeReader},
    semantic::{AstNodeId, AstNodeRef},
};

use grl_eval::GetPriority;
use grl_sources::Position;
use smallvec::SmallVec;

#[derive(Error, Debug, Clone)]
pub enum EvalErrorEnum {
    #[error("Unexpected Op")]
    UnexpectedOp,
    #[error("Symbol not found {0}")]
    SymbolNotFoud(String),
    #[error("Contains unresolved reference to PC")]
    CotainsPcReference,
    #[error("Expected a number")]
    ExpectedANumber,
    #[error("Unhandled unary term")]
    UnhandledUnaryTerm,
    #[error("Can't evaluate node")]
    UnableToEvaluate,
    #[error("Can't pop top!")]
    CantPopTop,
    #[error("Unknown function {0}")]
    UnknownFunction(String),
    #[error("Function {0} takes 1 argument")]
    WrongArity(String),
    #[error("sizeof expects a struct name")]
    ExpectedStructName,
    #[error("Unknown struct {0}")]
    UnknownStruct(String),
    #[error("Expression evaluates to a float; use round() to convert it to an integer")]
    FloatResult,
    #[error("Bitwise and shift operators require integer operands")]
    FloatBitwiseOp,
    #[error("Integer division by zero")]
    DivisionByZero,
    #[error("Integer division overflow")]
    DivisionOverflow,
}

#[derive(Error, Debug, Clone)]
pub struct EvalError {
    node: AstNodeId,
    pos: Position,
    #[source]
    pub source: EvalErrorEnum,
}

impl EvalError {
    pub fn new(source: EvalErrorEnum, node: AstNodeRef) -> Self {
        Self {
            node: node.id(),
            pos: node.value().pos,
            source,
        }
    }
}

impl Display for EvalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.source)
    }
}

impl From<EvalError> for AstError {
    fn from(err: EvalError) -> Self {
        AstError::from_node_id(err.source.to_string(), err.node, err.pos)
    }
}

impl GetPriority for AstNodeKind {
    fn priority(&self) -> Option<usize> {
        self.binary_operator().map(|(priority, _)| priority)
    }
}

/// Computed values need no token spelling, source location or AST payload.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Value {
    Int(i64),
    Float(f64),
}

impl Value {
    fn as_float(self) -> f64 {
        match self {
            Self::Int(i) => i as f64,
            Self::Float(f) => f,
        }
    }
}

/// Recursively evaluate an operand. Floats are allowed internally.
/// `struct_sizes` maps struct scope ids to their total byte size
/// (`sizeof(Name)` reads it).
fn eval_internal(
    symbols: &SymbolTreeReader,
    struct_sizes: &std::collections::HashMap<u64, usize>,
    n: AstNodeRef,
) -> Result<Value, EvalError> {
    use AstNodeKind::*;

    let i = &n.value().item;

    let get_sym_value = |name: &str| {
        symbols
            .get_symbol_info(name)
            .and_then(|si| si.value.ok_or(SymbolError::NoValue))
            .map(Value::Int)
    };

    let rez = match i {
        PostFixExpr => eval_postfix(symbols, struct_sizes, n)?,

        Label(LabelDefinition::Scoped(id)) => symbols
            .get_symbol_info_from_id(*id)
            .and_then(|si| si.value.ok_or(SymbolError::NoValue))
            .map(Value::Int)
            .map_err(|_| EvalError::new(EvalErrorEnum::CotainsPcReference, n))?,
        Label(LabelDefinition::Text(name)) => get_sym_value(name)
            .map_err(|_| EvalError::new(EvalErrorEnum::SymbolNotFoud(name.clone()), n))?,

        Pc => {
            get_sym_value("*").map_err(|_| EvalError::new(EvalErrorEnum::CotainsPcReference, n))?
        }

        UnaryTerm => {
            let mut c = n.children();
            let ops = c.next().unwrap();
            let num = c.next().unwrap();
            let r = eval_internal(symbols, struct_sizes, num)?;

            match (&ops.value().item, r) {
                (Sub, Value::Int(num)) => Value::Int(-num),
                (Sub, Value::Float(f)) => Value::Float(-f),
                _ => return Err(EvalError::new(EvalErrorEnum::UnhandledUnaryTerm, n)),
            }
        }

        Num(num, _) => Value::Int(*num),
        Fnum(f, _) => Value::Float(*f),

        // Compile-time function call: builtins execute at assembly time
        // and produce a value. Floats stay transient here; emitting them
        // requires an explicit conversion such as round(). The builtin
        // set is in one place, keyed by name, with per-builtin arity.
        Call(name) => {
            let args: SmallVec<[AstNodeRef; 2]> = n.children().collect();
            let (arity_min, arity_max) = match name.as_str() {
                "min" | "max" | "atan2" | "pow" => (2, 2),
                _ => (1, 1),
            };
            if args.len() < arity_min || args.len() > arity_max {
                return Err(EvalError::new(EvalErrorEnum::WrongArity(name.clone()), n));
            }

            // `sizeof(StructName)` — total struct size in bytes. The
            // argument is a struct name, not a value: resolve it to a
            // scope (chain-first, top-level fallback) and read the size
            // from the registry. A lone name parses as an Expr (postfix
            // by eval time) wrapping the label.
            if name == "sizeof" {
                let arg = args[0];
                let struct_name = match &arg.value().item {
                    Label(LabelDefinition::Text(name)) => name.clone(),
                    PostFixExpr => {
                        match arg.first_child().map(|c| c.value().item.clone()).as_ref() {
                            Some(Label(LabelDefinition::Text(name))) => name.clone(),
                            _ => return Err(EvalError::new(EvalErrorEnum::ExpectedStructName, n)),
                        }
                    }
                    _ => return Err(EvalError::new(EvalErrorEnum::ExpectedStructName, n)),
                };
                let tree = symbols.syms();
                let scope = crate::semantic::ast::find_visible_scope(
                    tree,
                    symbols.current_scope(),
                    &struct_name,
                )
                .ok_or_else(|| {
                    EvalError::new(EvalErrorEnum::UnknownStruct(struct_name.clone()), n)
                })?;
                let size = *struct_sizes.get(&scope).ok_or_else(|| {
                    EvalError::new(EvalErrorEnum::UnknownStruct(struct_name.clone()), n)
                })?;
                Value::Int(size as i64)
            } else {
                // 1-arg and 2-arg math/bit builtins.
                let a = eval_internal(symbols, struct_sizes, args[0])?;
                match name.as_str() {
                    "sin" => Value::Float(a.as_float().sin()),
                    "cos" => Value::Float(a.as_float().cos()),
                    "sqrt" => Value::Float(a.as_float().sqrt()),
                    "abs" => match a {
                        Value::Int(x) => Value::Int(x.abs()),
                        Value::Float(x) => Value::Float(x.abs()),
                    },
                    "floor" | "ceil" | "round" => match a {
                        Value::Int(_) => a,
                        Value::Float(x) => Value::Int(match name.as_str() {
                            "floor" => x.floor(),
                            "ceil" => x.ceil(),
                            _ => x.round(),
                        } as i64),
                    },
                    "hi" | "lo" => {
                        let Value::Int(x) = a else {
                            return Err(EvalError::new(EvalErrorEnum::ExpectedANumber, n));
                        };
                        Value::Int(if name == "hi" {
                            (x >> 8) & 0xff
                        } else {
                            x & 0xff
                        })
                    }
                    // 2-arg: min/max keep ints ints (promoting when a
                    // float is involved); atan2/pow are float math.
                    "min" | "max" => {
                        let b = eval_internal(symbols, struct_sizes, args[1])?;
                        match (a, b) {
                            (Value::Int(x), Value::Int(y)) => {
                                let v = if name == "min" { x.min(y) } else { x.max(y) };
                                Value::Int(v)
                            }
                            _ => {
                                let (x, y) = (a.as_float(), b.as_float());
                                let v = if name == "min" { x.min(y) } else { x.max(y) };
                                Value::Float(v)
                            }
                        }
                    }
                    "atan2" => {
                        let b = eval_internal(symbols, struct_sizes, args[1])?;
                        let (y, x) = (a.as_float(), b.as_float());
                        Value::Float(y.atan2(x))
                    }
                    "pow" => {
                        let b = eval_internal(symbols, struct_sizes, args[1])?;
                        let (x, y) = (a.as_float(), b.as_float());
                        Value::Float(x.powf(y))
                    }
                    _ => {
                        return Err(EvalError::new(
                            EvalErrorEnum::UnknownFunction(name.clone()),
                            n,
                        ))
                    }
                }
            }
        }

        _ => {
            return Err(EvalError::new(EvalErrorEnum::UnableToEvaluate, n));
        }
    };

    Ok(rez)
}

/// Evaluates a postfix expression
fn eval_postfix(
    symbols: &SymbolTreeReader,
    struct_sizes: &std::collections::HashMap<u64, usize>,
    n: AstNodeRef,
) -> Result<Value, EvalError> {
    // Three live values cover Stargate and the table benchmark. SmallVec
    // spills for deeper expressions, so this is not a language limit.
    let mut stack = SmallVec::<[Value; 3]>::new();
    let mut terms = n.children();
    while let Some(term) = terms.next() {
        let Some((_, op)) = term.value().item.binary_operator() else {
            stack.push(eval_internal(symbols, struct_sizes, term)?);
            continue;
        };
        let underflow = || EvalError::new(EvalErrorEnum::CantPopTop, term);
        let rhs = stack.pop().ok_or_else(underflow)?;
        let lhs = stack.pop().ok_or_else(underflow)?;
        let result = match (lhs, rhs) {
            (Value::Int(l), Value::Int(r)) => apply_int(op, l, r).map(Value::Int),
            _ => apply_float(op, lhs.as_float(), rhs.as_float())
                .map_err(|_| EvalErrorEnum::FloatBitwiseOp),
        };
        match result {
            Ok(value) => stack.push(value),
            Err(error) => {
                // Previously all operands were resolved before applying operators.
                // Preserve the priority of e.g. an unresolved forward reference.
                for remaining in terms {
                    if !remaining.value().item.is_op() {
                        eval_internal(symbols, struct_sizes, remaining)?;
                    }
                }
                return Err(EvalError::new(error, term));
            }
        }
    }
    stack
        .pop()
        .ok_or_else(|| EvalError::new(EvalErrorEnum::CantPopTop, n))
}

pub fn eval(
    symbols: &SymbolTreeReader,
    struct_sizes: &std::collections::HashMap<u64, usize>,
    n: AstNodeRef,
) -> Result<i64, EvalError> {
    let evaluate = || {
        let ret = eval_internal(symbols, struct_sizes, n)?;
        match ret {
            Value::Int(n) => Ok(n),
            Value::Float(_) => Err(EvalError::new(EvalErrorEnum::FloatResult, n)),
        }
    };
    #[cfg(feature = "eval-profile")]
    return crate::messages::measure_eval(evaluate);
    #[cfg(not(feature = "eval-profile"))]
    evaluate()
}

/// The integer semantics of a binary operator. Mirrors `apply_float`;
/// both live here so operator behaviour stays in one place.
fn apply_int(op: BinaryOp, l: i64, r: i64) -> Result<i64, EvalErrorEnum> {
    use BinaryOp::*;
    Ok(match op {
        Mul => l * r,
        Div if r == 0 => return Err(EvalErrorEnum::DivisionByZero),
        Div => l.checked_div(r).ok_or(EvalErrorEnum::DivisionOverflow)?,
        Add => l + r,
        Sub => l - r,
        ShiftL => l << (r as u64),
        ShiftR => l >> (r as u64),
        BitAnd => l & r,
        BitXor => l ^ r,
        BitOr => l | r,
        Equal => (l == r) as i64,
        NotEqual => (l != r) as i64,
        LessThan => (l < r) as i64,
        LessThanEqual => (l <= r) as i64,
        GreaterThan => (l > r) as i64,
        GreaterThanEqual => (l >= r) as i64,
        LogicalAnd => (l != 0 && r != 0) as i64,
        LogicalOr => (l != 0 || r != 0) as i64,
    })
}

/// The float semantics of a binary operator. Comparisons and logicals
/// yield integer 0/1 (usable in conditions); bitwise/shift operators
/// have no float meaning and are rejected.
fn apply_float(op: BinaryOp, l: f64, r: f64) -> Result<Value, ()> {
    use BinaryOp::*;
    Ok(match op {
        Mul => Value::Float(l * r),
        Div => Value::Float(l / r),
        Add => Value::Float(l + r),
        Sub => Value::Float(l - r),
        Equal => Value::Int((l == r) as i64),
        NotEqual => Value::Int((l != r) as i64),
        LessThan => Value::Int((l < r) as i64),
        LessThanEqual => Value::Int((l <= r) as i64),
        GreaterThan => Value::Int((l > r) as i64),
        GreaterThanEqual => Value::Int((l >= r) as i64),
        LogicalAnd => Value::Int((l != 0.0 && r != 0.0) as i64),
        LogicalOr => Value::Int((l != 0.0 || r != 0.0) as i64),
        ShiftL | ShiftR | BitAnd | BitXor | BitOr => return Err(()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        frontend::ParsedFrom,
        gazmsymbols::SymbolTree,
        semantic::{AstTree, ItemWithPos},
    };
    use AstNodeKind::*;

    fn int(x: i64) -> AstNodeKind {
        Num(x, ParsedFrom::Expression)
    }

    fn postfix(terms: impl IntoIterator<Item = AstNodeKind>) -> Result<i64, EvalError> {
        let item = |item| ItemWithPos {
            item,
            pos: Position::default(),
        };
        let mut tree = AstTree::new(item(PostFixExpr));
        for term in terms {
            tree.append(tree.root().id(), item(term));
        }
        let symbols = SymbolTree::new();
        eval(&symbols.get_root_reader(), &Default::default(), tree.root())
    }

    #[test]
    fn spilled_stack_preserves_operand_order_and_integer_precision() {
        // Four live operands. The first integer cannot round-trip through f64.
        let large = (1i64 << 53) + 1;
        assert_eq!(
            postfix([int(large), int(10), int(8), int(4), Div, Sub, Sub]).unwrap(),
            large - 8
        );
    }

    #[test]
    fn unresolved_operand_still_takes_priority_over_an_earlier_operator_error() {
        let missing = Label(LabelDefinition::Text("later".into()));
        let err = postfix([int(1), int(0), Div, missing, Add]).unwrap_err();
        assert!(matches!(err.source, EvalErrorEnum::SymbolNotFoud(ref name) if name == "later"));
    }

    #[test]
    fn invalid_integer_division_and_stack_underflow_report_errors() {
        assert!(matches!(
            postfix([int(1), int(0), Div]).unwrap_err().source,
            EvalErrorEnum::DivisionByZero
        ));
        assert!(matches!(
            postfix([int(i64::MIN), int(-1), Div]).unwrap_err().source,
            EvalErrorEnum::DivisionOverflow
        ));
        assert!(matches!(
            postfix([int(1), Add]).unwrap_err().source,
            EvalErrorEnum::CantPopTop
        ));
    }

    #[cfg(feature = "eval-profile")]
    #[test]
    fn profiling_counts_one_call_for_a_whole_expression() {
        let (value, _, report) = crate::messages::capture(|| postfix([int(42), int(6), Div]));
        assert_eq!(value.unwrap(), 7);
        assert_eq!(report.eval_calls, 1);
        assert!(report.phases.contains_key("expression_eval"));
    }
}
