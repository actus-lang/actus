/* A struct built and borrowed by a function in each of 20 000 000 iterations. */
#include <stdint.h>

/* `Int` is `int32_t` (ADR-0022), so the twin computes in 32 bits as well. */
struct point {
    int32_t x;
    int32_t y;
};

static int32_t sum(const struct point *self) { return self->x + self->y; }

int main(void) {
    int32_t total = 0;
    for (int32_t i = 0; i != 20000000; i++) {
        struct point p = {i % 7, 1};
        total += sum(&p);
    }
    return (int)(total % 100);
}
