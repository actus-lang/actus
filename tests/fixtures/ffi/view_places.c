/*
 * The places that two `abs` participants observe. An `abs` aggregate crosses
 * the C boundary as its address, and so does an `abs` result (ADR-0146,
 * REQ-CG-0043), so equal addresses are one place.
 */
#include <stdint.h>

#define SAME_PLACE(type) \
    int32_t same_##type(const void *left, const void *right) { return left == right; }

SAME_PLACE(point)
SAME_PLACE(page)
SAME_PLACE(shape)
SAME_PLACE(word)

/* An Actus `-> abs Point`: the address of the point that it observes. */
const void *seen_point(const void *point) { return point; }
