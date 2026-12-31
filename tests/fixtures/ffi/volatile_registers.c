#include <stddef.h>
#include <stdint.h>

/* The descriptor of a register block, as the runtime reads it (ADR-0101). */
struct volatile_address {
    uint32_t magic;
    volatile uint32_t *address;
    size_t byte_length;
    size_t alignment;
    size_t target_size;
    size_t target_alignment;
    uint8_t writable;
};

static volatile uint32_t registers[2] = {7, 40};

static struct volatile_address readable = {0x41564F4Cu, registers, 8, 4, 8, 4, 0};
static struct volatile_address writable = {0x41564F4Cu, registers, 8, 4, 8, 4, 1};

struct volatile_address *readable_registers(void) { return &readable; }

struct volatile_address *writable_registers(void) { return &writable; }

static volatile uint32_t other_registers[2] = {8, 50};

static struct volatile_address other_readable = {0x41564F4Cu, other_registers, 8, 4, 8, 4, 0};
static struct volatile_address other_writable = {0x41564F4Cu, other_registers, 8, 4, 8, 4, 1};

struct volatile_address *readable_other_registers(void) { return &other_readable; }

struct volatile_address *writable_other_registers(void) { return &other_writable; }
