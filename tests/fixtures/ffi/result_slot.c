/*
 * C functions that return Actus aggregates through the caller's result slot
 * (ADR-0147, REQ-FFI-0001): each takes the slot's address as its first
 * argument, writes the value by the REQ-CG-0022 layout and returns nothing.
 */
#include <stdint.h>
#include <string.h>

/* Result[Int, Fault]: u32 tag at 0 (Ok = 0, Err = 1), payload at 4, 8 bytes. */
void fixture_half(void *result, int32_t value) {
    uint32_t tag = 0;
    uint32_t payload = (uint32_t)(value / 2);
    if (value < 0) {
        tag = 1;
        payload = 1; /* Fault.Negative */
    } else if (value % 2 != 0) {
        tag = 1;
        payload = 0; /* Fault.Odd */
    }
    memcpy(result, &tag, sizeof tag);
    memcpy((uint8_t *)result + 4, &payload, sizeof payload);
}

/* struct Pair { left: Int, right: Int }: two i32 fields, 8 bytes. */
void fixture_pair(void *result, int32_t left, int32_t right) {
    memcpy(result, &left, sizeof left);
    memcpy((uint8_t *)result + 4, &right, sizeof right);
}

/* Array[u8, 4]: four consecutive bytes from `first`. */
void fixture_bytes(void *result, uint8_t first) {
    uint8_t *bytes = result;
    for (uint8_t index = 0; index < 4; index++) {
        bytes[index] = (uint8_t)(first + index);
    }
}

/* pack Word { storage: u32 }: `low` in bits 0 to 7, the rest zero. */
void fixture_word(void *result, uint8_t low) {
    uint32_t storage = low;
    memcpy(result, &storage, sizeof storage);
}

/* Option[Int]: u32 tag at 0 (None = 0, Some = 1), payload at 4, 8 bytes. */
void fixture_find(void *result, int32_t value) {
    uint32_t tag = value == 0 ? 0u : 1u;
    memcpy(result, &tag, sizeof tag);
    if (tag == 1) {
        memcpy((uint8_t *)result + 4, &value, sizeof value);
    }
}
