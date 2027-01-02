/* What stays in the stack of a program after a verb has returned (tests/secrets_native.rs). */
#include <stdint.h>

struct key {
    uint64_t words[4];
};

enum { SEARCHED_BYTES = 65536 };

/* Every word of a key. Only its complement is written in this file, so the one that looks for the
   word never leaves it in memory. */
static volatile uint64_t complement = 0xa5a4a3a2a1a0c3c2ULL;

/* Gives the key where the caller says, and has it nowhere else. */
struct key fixture_key(void) {
    struct key made;
    for (int index = 0; index < 4; index++) {
        made.words[index] = ~complement;
    }
    return made;
}

int fixture_same(const struct key *left) {
    return left->words[0] == ~complement && left->words[3] == ~complement;
}

/* How many words of a key lie in the part of the stack that the verbs that returned have used. */
__attribute__((noinline)) int fixture_remains(void) {
    const volatile uint64_t *here = __builtin_frame_address(0);
    int found = 0;
    for (int index = 1; index <= SEARCHED_BYTES / 8; index++) {
        found += ~here[-index] == complement;
    }
    return found;
}
