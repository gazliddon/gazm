//! Numeric operations shared by semantic evaluation and IR replay.
use crate::BinaryOp;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Number {
    Int(i64),
    Float(f64),
}

impl Number {
    pub fn as_float(self) -> f64 {
        match self {
            Self::Int(n) => n as f64,
            Self::Float(n) => n,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Builtin {
    Sin,
    Cos,
    Sqrt,
    Abs,
    Floor,
    Ceil,
    Round,
    Hi,
    Lo,
    Min,
    Max,
    Atan2,
    Pow,
}

impl Builtin {
    pub fn lookup(name: &str) -> Option<Self> {
        use Builtin::*;
        Some(match name {
            "sin" => Sin,
            "cos" => Cos,
            "sqrt" => Sqrt,
            "abs" => Abs,
            "floor" => Floor,
            "ceil" => Ceil,
            "round" => Round,
            "hi" => Hi,
            "lo" => Lo,
            "min" => Min,
            "max" => Max,
            "atan2" => Atan2,
            "pow" => Pow,
            _ => return None,
        })
    }

    pub fn arity(self) -> usize {
        match self {
            Self::Min | Self::Max | Self::Atan2 | Self::Pow => 2,
            _ => 1,
        }
    }

    /// A missing result means the operands do not fit the function signature.
    pub fn apply(self, args: &[Number]) -> Option<Number> {
        use Builtin::*;
        use Number::*;
        Some(match (self, args) {
            (Sin, [a]) => Float(a.as_float().sin()),
            (Cos, [a]) => Float(a.as_float().cos()),
            (Sqrt, [a]) => Float(a.as_float().sqrt()),
            (Abs, [Int(n)]) => Int(n.wrapping_abs()),
            (Abs, [Float(n)]) => Float(n.abs()),
            (Floor | Ceil | Round, [Int(n)]) => Int(*n),
            (Floor, [Float(n)]) => Int(n.floor() as i64),
            (Ceil, [Float(n)]) => Int(n.ceil() as i64),
            (Round, [Float(n)]) => Int(n.round() as i64),
            (Hi, [Int(n)]) => Int((n >> 8) & 255),
            (Lo, [Int(n)]) => Int(n & 255),
            (Min, [Int(a), Int(b)]) => Int(*a.min(b)),
            (Max, [Int(a), Int(b)]) => Int(*a.max(b)),
            (Min, [a, b]) => Float(a.as_float().min(b.as_float())),
            (Max, [a, b]) => Float(a.as_float().max(b.as_float())),
            (Atan2, [y, x]) => Float(y.as_float().atan2(x.as_float())),
            (Pow, [x, y]) => Float(x.as_float().powf(y.as_float())),
            _ => return None,
        })
    }
}
/// The float semantics of a binary operator. Comparisons and logicals
/// yield integer 0/1 (usable in conditions); bitwise/shift operators
/// have no float meaning and are rejected.
pub fn apply_float(op: BinaryOp, l: f64, r: f64) -> Option<Number> {
    use BinaryOp::*;
    Some(match op {
        Mul => Number::Float(l * r),
        Div => Number::Float(l / r),
        Add => Number::Float(l + r),
        Sub => Number::Float(l - r),
        Equal => Number::Int((l == r) as i64),
        NotEqual => Number::Int((l != r) as i64),
        LessThan => Number::Int((l < r) as i64),
        LessThanEqual => Number::Int((l <= r) as i64),
        GreaterThan => Number::Int((l > r) as i64),
        GreaterThanEqual => Number::Int((l >= r) as i64),
        LogicalAnd => Number::Int((l != 0.0 && r != 0.0) as i64),
        LogicalOr => Number::Int((l != 0.0 || r != 0.0) as i64),
        ShiftL | ShiftR | BitAnd | BitXor | BitOr => return None,
    })
}
