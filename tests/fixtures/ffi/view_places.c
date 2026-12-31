/*
 * The places that two `abs` participants observe. An `abs` aggregate crosses
 * the C boundary as its address, and so does an `abs` result (ADR-0146,
 * REQ-CG-0043), so equal addresses are one place.
 */
#include <stddef.h>
#include <stdint.h>

#define SAME_PLACE(type) \
    int32_t same_##type(const void *left, const void *right) { return left == right; }

SAME_PLACE(point)
SAME_PLACE(page)
SAME_PLACE(shape)
SAME_PLACE(word)

/*
 * Arrays of two views (REQ-CG-0088): the addresses of two pages, and the headers of
 * two buffers, three words each.
 */
const void *two_pages(const void *first, const void *second) {
    static const void *pages[2];
    pages[0] = first;
    pages[1] = second;
    return pages;
}

struct view { const uint8_t *data; size_t length; size_t capacity; };

const void *two_texts(const struct view *first, const struct view *second) {
    static struct view texts[2];
    texts[0] = *first;
    texts[1] = *second;
    return texts;
}

/* An Actus `-> abs Point`: the address of the point that it observes. */
const void *seen_point(const void *point) { return point; }
