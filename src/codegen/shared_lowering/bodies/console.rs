//! The function of the runtime that performs a console action.

use crate::codegen::BackendValueType;
use crate::semantic::{ConsoleForm, ConsoleStream};

/// What a console action writes, and where.
#[derive(Clone, Copy)]
pub(in crate::codegen::shared_lowering) struct ConsoleCall {
    pub(in crate::codegen::shared_lowering) stream: ConsoleStream,
    pub(in crate::codegen::shared_lowering) newline: bool,
    pub(in crate::codegen::shared_lowering) form: ConsoleForm,
}

/// The kind of the value that a console action writes. The type of the value decides it: the label
/// was compared with the type, or it is `value:`, which names no kind.
/// REQ-STD-0026
#[derive(Clone, Copy)]
pub(in crate::codegen::shared_lowering) enum ConsoleValue {
    Bool,
    Integer { signed: bool, width: u8 },
    String,
    Buffer,
}

/// The parameter that a function of the runtime takes an integer as. A number that fits `i32` has
/// the 32-bit function; every other one goes through the signed or the unsigned 64-bit one.
#[derive(Clone, Copy, Eq, PartialEq)]
enum IntegerParameter {
    Int32,
    Signed64,
    Unsigned64,
}

const INT: BackendValueType = BackendValueType::Integer { signed: true, width: 32 };

impl ConsoleCall {
    /// The function that writes a value of the kind `value`, and the type that the value has to
    /// have there, when it is not an address. `None` for an integer that the runtime does not
    /// write, which is one of more than 64 bits, and for a value that the form does not take.
    /// REQ-STD-0001, REQ-STD-0002, REQ-STD-0010
    pub(in crate::codegen::shared_lowering) fn function(
        self,
        value: ConsoleValue,
    ) -> Option<(&'static str, Option<BackendValueType>)> {
        let formatted = matches!(self.form, ConsoleForm::FormattedInt | ConsoleForm::FormattedBool);
        match value {
            ConsoleValue::Bool if formatted => Some((self.format_symbol(None), Some(INT))),
            ConsoleValue::Bool => Some((self.bool_symbol(), Some(INT))),
            ConsoleValue::Integer { signed, width } => {
                let integer = self.integer_parameter(signed, width)?;
                let symbol = match formatted {
                    true => self.format_symbol(Some(integer)),
                    false => self.integer_symbol(integer),
                };
                Some((symbol, Some(integer.ty())))
            }
            ConsoleValue::String | ConsoleValue::Buffer if formatted => None,
            ConsoleValue::String => Some((self.string_symbol(), None)),
            ConsoleValue::Buffer => Some((self.buffer_symbol(), None)),
        }
    }

    fn writes_to_error(self) -> bool {
        self.stream == ConsoleStream::Error
    }

    /// REQ-STD-0010: `print` and `eprint` write through the 64-bit functions, which end no line;
    /// `println` and `eprintln` have a function for each class of numbers.
    fn integer_parameter(self, signed: bool, width: u8) -> Option<IntegerParameter> {
        match (signed, width) {
            (_, 65..) => None,
            (true, ..=32) | (false, ..=31) if self.newline => Some(IntegerParameter::Int32),
            (true, _) | (false, ..=31) => Some(IntegerParameter::Signed64),
            (false, _) => Some(IntegerParameter::Unsigned64),
        }
    }

    /// The function that writes one integer, or one `Bool` for `None`, into a format.
    /// REQ-STD-0001, REQ-STD-0010
    fn format_symbol(self, integer: Option<IntegerParameter>) -> &'static str {
        use crate::runtime as rt;
        use IntegerParameter::{Int32, Signed64, Unsigned64};
        match (self.newline, self.writes_to_error(), integer) {
            (true, false, None) => rt::PRINT_FORMAT_BOOL_SYMBOL,
            (true, true, None) => rt::PRINT_FORMAT_BOOL_STDERR_SYMBOL,
            (true, false, Some(Int32)) => rt::PRINT_FORMAT_INT_SYMBOL,
            (true, true, Some(Int32)) => rt::PRINT_FORMAT_INT_STDERR_SYMBOL,
            (true, false, Some(Signed64)) => rt::PRINT_FORMAT_I64_SYMBOL,
            (true, true, Some(Signed64)) => rt::PRINT_FORMAT_I64_STDERR_SYMBOL,
            (true, false, Some(Unsigned64)) => rt::PRINT_FORMAT_U64_SYMBOL,
            (true, true, Some(Unsigned64)) => rt::PRINT_FORMAT_U64_STDERR_SYMBOL,
            (false, false, None) => rt::WRITE_FORMAT_BOOL_SYMBOL,
            (false, true, None) => rt::WRITE_FORMAT_BOOL_STDERR_SYMBOL,
            (false, false, Some(Unsigned64)) => rt::WRITE_FORMAT_U64_SYMBOL,
            (false, true, Some(Unsigned64)) => rt::WRITE_FORMAT_U64_STDERR_SYMBOL,
            (false, false, Some(Int32 | Signed64)) => rt::WRITE_FORMAT_I64_SYMBOL,
            (false, true, Some(Int32 | Signed64)) => rt::WRITE_FORMAT_I64_STDERR_SYMBOL,
        }
    }

    fn integer_symbol(self, integer: IntegerParameter) -> &'static str {
        use crate::runtime as rt;
        use IntegerParameter::{Int32, Signed64, Unsigned64};
        match (self.newline, self.writes_to_error(), integer) {
            (true, false, Int32) => rt::PRINT_INT_SYMBOL,
            (true, true, Int32) => rt::PRINT_INT_STDERR_SYMBOL,
            (true, false, Signed64) => rt::PRINT_I64_SYMBOL,
            (true, true, Signed64) => rt::PRINT_I64_STDERR_SYMBOL,
            (true, false, Unsigned64) => rt::PRINT_U64_SYMBOL,
            (true, true, Unsigned64) => rt::PRINT_U64_STDERR_SYMBOL,
            (false, false, Unsigned64) => rt::WRITE_U64_SYMBOL,
            (false, true, Unsigned64) => rt::WRITE_U64_STDERR_SYMBOL,
            (false, false, Int32 | Signed64) => rt::WRITE_I64_SYMBOL,
            (false, true, Int32 | Signed64) => rt::WRITE_I64_STDERR_SYMBOL,
        }
    }

    fn bool_symbol(self) -> &'static str {
        use crate::runtime as rt;
        match (self.newline, self.writes_to_error()) {
            (true, false) => rt::PRINT_BOOL_SYMBOL,
            (true, true) => rt::PRINT_BOOL_STDERR_SYMBOL,
            (false, false) => rt::WRITE_BOOL_SYMBOL,
            (false, true) => rt::WRITE_BOOL_STDERR_SYMBOL,
        }
    }

    fn string_symbol(self) -> &'static str {
        use crate::runtime as rt;
        match (self.newline, self.writes_to_error()) {
            (true, false) => rt::PRINT_STRING_SYMBOL,
            (true, true) => rt::PRINT_STRING_STDERR_SYMBOL,
            (false, false) => rt::WRITE_STRING_STDOUT_SYMBOL,
            (false, true) => rt::WRITE_STRING_STDERR_SYMBOL,
        }
    }

    fn buffer_symbol(self) -> &'static str {
        use crate::runtime as rt;
        match (self.newline, self.writes_to_error()) {
            (true, false) => rt::PRINT_LINE_BUFFER_STDOUT_SYMBOL,
            (true, true) => rt::PRINT_LINE_BUFFER_STDERR_SYMBOL,
            (false, false) => rt::PRINT_BUFFER_STDOUT_SYMBOL,
            (false, true) => rt::PRINT_BUFFER_STDERR_SYMBOL,
        }
    }
}

impl IntegerParameter {
    fn ty(self) -> BackendValueType {
        match self {
            Self::Int32 => INT,
            Self::Signed64 => BackendValueType::Integer { signed: true, width: 64 },
            Self::Unsigned64 => BackendValueType::Integer { signed: false, width: 64 },
        }
    }
}
