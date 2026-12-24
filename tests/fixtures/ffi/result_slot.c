/*
 * C functions that return Actus aggregates through the caller's result slot
 * (ADR-0147, REQ-FFI-0001): each takes the slot's address as its first
 * argument, writes the value by the REQ-CG-0022 layout and returns nothing.
 */
#include <stddef.h>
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

/* The header of a buffer view, which a field and a payload hold (REQ-CG-0045). */
struct view {
    const uint8_t *data;
    size_t length;
    size_t capacity;
};

/* Option[abs Buffer]: u32 tag at 0, the header behind it at its own alignment. */
struct option_view {
    uint32_t tag;
    struct view view;
};

/* struct Seen { abs bytes: Buffer, n: Int }. */
struct seen {
    struct view bytes;
    int32_t n;
};

void fixture_seen(struct option_view *result, const struct view *bytes, int32_t wanted) {
    result->tag = wanted ? 1 : 0;
    if (wanted) {
        result->view = *bytes;
    }
}

void fixture_holder(struct seen *result, const struct view *bytes, int32_t n) {
    result->bytes = *bytes;
    result->n = n;
}

int32_t fixture_count(const struct seen *seen) {
    return (int32_t)seen->bytes.length + seen->n;
}

/* enum Reading { Wide(u64), Three { a: Int, b: Int, c: Int } }: a C compiler lays it out. */
struct reading {
    uint32_t tag;
    union {
        uint64_t wide;
        int32_t three[3];
    } payload;
};

void fixture_reading(struct reading *result, int32_t wide) {
    if (wide) {
        result->tag = 0;
        result->payload.wide = UINT64_MAX;
        return;
    }
    result->tag = 1;
    result->payload.three[0] = 1;
    result->payload.three[1] = 2;
    result->payload.three[2] = 3;
}

uint64_t fixture_sum(const struct reading *reading) {
    const int32_t *three = reading->payload.three;
    if (reading->tag == 0) {
        return reading->payload.wide;
    }
    return (uint64_t)(three[0] * 100 + three[1] * 10 + three[2]);
}

/* Option[abs Fault]: u32 tag at 0, and at 4 the tag of the Fault (REQ-CG-0069). */
struct option_fault {
    uint32_t tag;
    uint32_t fault;
};

void fixture_mode(struct option_fault *result, int32_t wanted) {
    result->tag = wanted < 2 ? 1 : 0;
    result->fault = wanted < 2 ? (uint32_t)wanted : 0;
}
