//! Numbers of more than 64 bits. Cranelift has the type `I128` and most of its operations; the
//! constant, the exact multiplication and the division are made here from what it has, so that
//! neither the linker nor the ABI of a support library takes part in them.
//! REQ-CG-0074

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::{BlockArg, InstBuilder, Type, Value, types};
use cranelift_frontend::FunctionBuilder;

/// The number `number` of the integer type `ty`, which holds it.
pub(in crate::codegen::cranelift) fn integer_constant(
    builder: &mut FunctionBuilder<'_>,
    ty: Type,
    number: i128,
) -> Value {
    if ty != types::I128 {
        return builder.ins().iconst(ty, number as i64);
    }
    let low = builder.ins().iconst(types::I64, number as i64);
    let high = builder.ins().iconst(types::I64, (number >> 64) as i64);
    builder.ins().iconcat(low, high)
}

/// The low 128 bits of `left * right` and whether the exact product is no number of 128 bits.
pub(super) fn overflowing_product(
    builder: &mut FunctionBuilder<'_>,
    signed: bool,
    left: Value,
    right: Value,
) -> (Value, Value) {
    if !signed {
        return unsigned_product(builder, left, right);
    }
    let [left_size, right_size] = [left, right].map(|number| builder.ins().iabs(number));
    let (size, overflow) = unsigned_product(builder, left_size, right_size);
    let signs = builder.ins().bxor(left, right);
    let negative = is_negative(builder, signs);
    // The size of the smallest number is one more than the largest number.
    let [smallest, largest] =
        [i128::MIN, i128::MAX].map(|bound| integer_constant(builder, types::I128, bound));
    let limit = builder.ins().select(negative, smallest, largest);
    let beyond = builder.ins().icmp(IntCC::UnsignedGreaterThan, size, limit);
    (builder.ins().imul(left, right), builder.ins().bor(overflow, beyond))
}

/// With each factor in two halves of 64 bits, the product of the high halves is beyond 128 bits
/// unless one of them is zero, and then one of the products of a high and a low half is zero too.
fn unsigned_product(
    builder: &mut FunctionBuilder<'_>,
    left: Value,
    right: Value,
) -> (Value, Value) {
    let (left_low, left_high) = builder.ins().isplit(left);
    let (right_low, right_high) = builder.ins().isplit(right);
    let left_wide = builder.ins().icmp_imm_u(IntCC::NotEqual, left_high, 0);
    let right_wide = builder.ins().icmp_imm_u(IntCC::NotEqual, right_high, 0);
    let mut overflow = builder.ins().band(left_wide, right_wide);
    let mut middle = builder.ins().iconst(types::I64, 0);
    for (high, low) in [(left_high, right_low), (right_high, left_low)] {
        let beyond = builder.ins().umulhi(high, low);
        let beyond = builder.ins().icmp_imm_u(IntCC::NotEqual, beyond, 0);
        overflow = builder.ins().bor(overflow, beyond);
        let within = builder.ins().imul(high, low);
        middle = builder.ins().bor(middle, within);
    }
    let carried = builder.ins().umulhi(left_low, right_low);
    let (_, beyond) = builder.ins().uadd_overflow(carried, middle);
    (builder.ins().imul(left, right), builder.ins().bor(overflow, beyond))
}

/// The quotient and the remainder of `left` and `right`, which is not zero. The quotient is cut
/// towards zero and the remainder has the sign of `left`, as for the narrower types.
pub(super) fn quotient_and_remainder(
    builder: &mut FunctionBuilder<'_>,
    signed: bool,
    left: Value,
    right: Value,
) -> (Value, Value) {
    if !signed {
        return unsigned_quotient_and_remainder(builder, left, right);
    }
    let [left_size, right_size] = [left, right].map(|number| builder.ins().iabs(number));
    let (quotient, remainder) = unsigned_quotient_and_remainder(builder, left_size, right_size);
    let signs = builder.ins().bxor(left, right);
    (with_sign_of(builder, quotient, signs), with_sign_of(builder, remainder, left))
}

/// The long division: each of the 128 turns brings the next bit of the dividend down into the
/// rest and takes the divisor away from it when it fits.
fn unsigned_quotient_and_remainder(
    builder: &mut FunctionBuilder<'_>,
    dividend: Value,
    divisor: Value,
) -> (Value, Value) {
    let (turn, done) = (builder.create_block(), builder.create_block());
    let [rest, digits] = [(); 2].map(|()| builder.append_block_param(turn, types::I128));
    let left = builder.append_block_param(turn, types::I32);
    let zero = integer_constant(builder, types::I128, 0);
    let turns = builder.ins().iconst(types::I32, 128);
    let start = [zero, dividend, turns].map(BlockArg::Value);
    builder.ins().jump(turn, &start);

    builder.switch_to_block(turn);
    let carried = is_negative(builder, rest);
    let next = is_negative(builder, digits);
    let next = builder.ins().uextend(types::I128, next);
    let raised = builder.ins().iadd(rest, rest);
    let raised = builder.ins().bor(raised, next);
    let holds = builder.ins().icmp(IntCC::UnsignedGreaterThanOrEqual, raised, divisor);
    let fits = builder.ins().bor(carried, holds);
    let taken = builder.ins().isub(raised, divisor);
    let rest = builder.ins().select(fits, taken, raised);
    let digit = builder.ins().uextend(types::I128, fits);
    let digits = builder.ins().iadd(digits, digits);
    let digits = builder.ins().bor(digits, digit);
    let left = builder.ins().iadd_imm_s(left, -1);
    let again = [rest, digits, left].map(BlockArg::Value);
    builder.ins().brif(left, turn, &again, done, &[]);
    builder.seal_block(turn);
    builder.seal_block(done);
    builder.switch_to_block(done);
    (digits, rest)
}

fn with_sign_of(builder: &mut FunctionBuilder<'_>, size: Value, sign: Value) -> Value {
    let negative = is_negative(builder, sign);
    let negated = builder.ins().ineg(size);
    builder.ins().select(negative, negated, size)
}

/// Whether the highest bit of `number`, which has 128 bits, is set.
fn is_negative(builder: &mut FunctionBuilder<'_>, number: Value) -> Value {
    let (_, high) = builder.ins().isplit(number);
    builder.ins().icmp_imm_s(IntCC::SignedLessThan, high, 0)
}
