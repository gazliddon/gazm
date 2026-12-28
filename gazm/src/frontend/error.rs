#![deny(unused_imports)]
use super::{to_pos, TSpan};
use crate::{help::ErrCode, vars::VarsErrorKind};
use grl_sources::{Position, SourceErrorType};
use grl_utils::FileError;
use thiserror::Error;
use unraveler::{ParseError, ParseErrorKind, Severity};

pub type PResult<'a, T> = Result<(TSpan<'a>, T), FrontEndError>;

impl From<ErrCode> for FrontEndErrorKind {
    fn from(value: ErrCode) -> Self {
        FrontEndErrorKind::HelpText(value)
    }
}

#[derive(Debug, Error, Clone, PartialEq)]
pub enum FrontEndErrorKind {
    #[error("{0}")]
    HelpText(ErrCode),
    #[error(transparent)]
    CpuAssembly(#[from] CpuAssemblyErrorKind),
    #[error(transparent)]
    SourceError(#[from] SourceErrorType),
    #[error(transparent)]
    FileError(#[from] FileError),
    #[error("vars error {0}")]
    VarsError(#[from] VarsErrorKind),

    #[error(transparent)]
    ParseError(#[from] ParseErrorKind),

    #[error("You cannot define a macro inside a macro definition")]
    IllegalMacroDefinition,

    #[error("Unable to find next line")]
    UnableToFindNextLine,

    #[error("Unexpected character")]
    Unexpected,

    #[error("Invalid number")]
    InvalidNumber,

    #[error("Invalid string literal")]
    InvalidString,

    #[error("Invalid character literal")]
    InvalidCharacterLiteral,

    #[error("Expected close bracket ')'")]
    NoCloseBracket,
    #[error("Expected close square bracket ']'")]
    NoCloseSqBracket,
    #[error("Expected close brace '}}'")]
    NoCloseBrace,
}

impl FrontEndErrorKind {
    pub(crate) fn help_code(&self) -> Option<ErrCode> {
        use CpuAssemblyErrorKind as Cpu;
        Some(match self {
            Self::HelpText(code) => *code,
            Self::CpuAssembly(kind) => match kind {
                Cpu::ThisAddrModeUnsupported(_) | Cpu::AddrModeUnsupported => {
                    ErrCode::UnsupportedAddressingMode
                }
                Cpu::MissingOperand => ErrCode::MissingOperand,
                Cpu::UnknownOpcode(_) => ErrCode::UnknownOpcode,
                Cpu::OperandsDontMatch => ErrCode::OperandsDontMatch,
            },
            Self::FileError(FileError::FileNotFound(..)) => ErrCode::FileNotFound,
            Self::InvalidNumber => ErrCode::InvalidNumber,
            Self::InvalidString => ErrCode::InvalidString,
            Self::InvalidCharacterLiteral => ErrCode::InvalidCharacterLiteral,
            Self::NoCloseBracket => ErrCode::NoCloseBracket,
            Self::NoCloseSqBracket => ErrCode::NoCloseSqBracket,
            Self::NoCloseBrace => ErrCode::NoCloseBrace,
            Self::Unexpected => ErrCode::Unexpected,
            Self::IllegalMacroDefinition => ErrCode::IllegalMacroDefinition,

            _ => return None,
        })
    }
}

pub type FeResult<T> = Result<T, FrontEndError>;

/// CPU-backend assembly errors, shared by all backends. Addressing-mode
/// payloads are stringified because each backend's mode type differs.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum CpuAssemblyErrorKind {
    #[error("This {0} is not supported for this opcode")]
    ThisAddrModeUnsupported(String),
    #[error("Addressing mode is not supported for this opcode")]
    AddrModeUnsupported,

    #[error("Unknown {0} opcode")]
    UnknownOpcode(&'static str),
    #[error("This opcode needs an operand")]
    MissingOperand,
    #[error("Operands do not match any form of this opcode")]
    OperandsDontMatch,
}

#[derive(Clone, Debug, Error)]
pub struct FrontEndError {
    pub position: Position,
    pub kind: FrontEndErrorKind,
    pub severity: Severity,
}

impl std::fmt::Display for FrontEndError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.kind)?;
        Ok(())
    }
}

impl<T> From<FrontEndError> for Result<T, FrontEndError> {
    fn from(value: FrontEndError) -> Self {
        Err(value)
    }
}

pub fn err_nomatch<T>(sp: TSpan) -> PResult<T> {
    Err(FrontEndError::error(sp, ParseErrorKind::NoMatch))
}

pub fn err_kind_nomatch(sp: TSpan) -> FrontEndError {
    FrontEndError::error(sp, ParseErrorKind::NoMatch)
}

pub fn err_error<T, E: Into<FrontEndErrorKind>>(sp: TSpan, kind: E) -> PResult<T> {
    FrontEndError::error(sp, kind).into()
}

pub fn err_fatal<T, E: Into<FrontEndErrorKind>>(sp: TSpan, kind: E) -> PResult<T> {
    FrontEndError::fatal(sp, kind).into()
}
pub fn error<E: Into<FrontEndErrorKind>>(sp: TSpan, kind: E) -> FrontEndError {
    FrontEndError::error(sp, kind)
}

pub fn fatal<E: Into<FrontEndErrorKind>>(sp: TSpan, kind: E) -> FrontEndError {
    FrontEndError::fatal(sp, kind)
}

impl FrontEndError {
    #[inline]
    pub fn new<E: Into<FrontEndErrorKind>>(sp: TSpan, kind: E, severity: Severity) -> Self {
        Self {
            position: to_pos(sp),
            kind: kind.into(),
            severity,
        }
    }

    pub fn change_kind<E: Into<FrontEndErrorKind>>(self, k: E) -> Self {
        Self {
            kind: k.into(),
            ..self
        }
    }

    pub fn fatal<E: Into<FrontEndErrorKind>>(sp: TSpan, kind: E) -> Self {
        Self::new(sp, kind, Severity::Fatal)
    }

    pub fn error_pos<E: Into<FrontEndErrorKind>>(position: Position, kind: E) -> Self {
        Self {
            position,
            kind: kind.into(),
            severity: Severity::Error,
        }
    }

    #[inline]
    pub fn error<E: Into<FrontEndErrorKind>>(sp: TSpan, kind: E) -> Self {
        Self::new(sp, kind, Severity::Error)
    }

    pub fn no_match_error(sp: TSpan) -> Self {
        Self::new(
            sp,
            FrontEndErrorKind::ParseError(ParseErrorKind::NoMatch),
            Severity::Fatal,
        )
    }
}

impl<'a> ParseError<TSpan<'a>> for FrontEndError {
    #[inline]
    fn from_error_kind(input: TSpan, kind: ParseErrorKind, severity: Severity) -> Self {
        Self::new(input, kind, severity)
    }

    fn change_kind(self, kind: ParseErrorKind) -> Self {
        FrontEndError::change_kind(self, kind)
    }

    fn set_severity(self, severity: Severity) -> Self {
        Self { severity, ..self }
    }

    fn severity(&self) -> Severity {
        self.severity
    }

    fn merge(self, other: Self) -> Self {
        // Keep the furthest diagnostic, preserving fatal severity from either branch.
        let severity = if self.severity == Severity::Fatal || other.severity == Severity::Fatal {
            Severity::Fatal
        } else {
            Severity::Error
        };

        if other.position.offset() > self.position.offset() {
            Self { severity, ..other }
        } else {
            Self { severity, ..self }
        }
    }

    fn append(input: TSpan, kind: ParseErrorKind, other: Self) -> Self {
        // Put the current diagnostic first to keep it on a tie.
        Self::from_error(input, kind).merge(other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend::{create_source_file, to_tokens_no_comment, ParseArena, ParseInputs};
    use crate::opts::Opts;

    #[test]
    fn merging_misses_keeps_the_furthest_position_and_fatal_severity() {
        let source = create_source_file("1 + 2");
        let tokens = to_tokens_no_comment(&source);
        let opts = Opts::default();
        let arena = ParseArena::default();
        let inputs = ParseInputs::new(&source, &opts, &arena);
        let start = inputs.span(&tokens);
        let last = start.drop(2).unwrap();
        let first = FrontEndError::fatal(start, FrontEndErrorKind::Unexpected);
        let miss = FrontEndError::from_error(last, ParseErrorKind::NoMatch);
        for error in [
            first.clone().merge(miss.clone()),
            miss.clone().merge(first.clone()),
            FrontEndError::append(last, ParseErrorKind::NoMatch, first),
        ] {
            assert_eq!(error.position.offset(), 4);
            assert_eq!(
                error.kind,
                FrontEndErrorKind::ParseError(ParseErrorKind::NoMatch)
            );
            assert_eq!(error.severity, Severity::Fatal);
        }
        let tied = FrontEndError::append(last, ParseErrorKind::UnconsumedInput, miss);
        assert_eq!(
            tied.kind,
            FrontEndErrorKind::ParseError(ParseErrorKind::UnconsumedInput)
        );
        assert_eq!(tied.severity, Severity::Error);
    }
}
