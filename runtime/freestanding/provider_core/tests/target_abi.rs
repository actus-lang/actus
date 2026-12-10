use std::sync::atomic::{AtomicUsize, Ordering};

use actus_freestanding_region_provider::{
    ActusBuffer, RegionAbiLayout, actus_region_cancel, actus_region_close, actus_region_drop,
    actus_region_open, actus_region_publish, actus_region_read, actus_region_write,
};

static BUFFER_RELEASES: AtomicUsize = AtomicUsize::new(0usize);

#[unsafe(no_mangle)]
unsafe extern "C" fn actus_buffer_drop(_handle: *mut ActusBuffer) {
    BUFFER_RELEASES.fetch_add(1usize, Ordering::SeqCst);
}

/// A caller's result slot: 16 bytes at eight-byte alignment, large enough for
/// every result layout of the provider and filled with a pattern no bridge
/// writes.
fn result_slot() -> [u64; 2] {
    [u64::MAX; 2]
}

fn slot_pointer(slot: &mut [u64; 2]) -> *mut u8 {
    slot.as_mut_ptr().cast()
}

unsafe fn result_discriminant(result: *mut u8) -> u32 {
    unsafe { std::ptr::read_unaligned(result.cast::<u32>()) }
}

#[test]
fn target_abi_links_and_runs_region_lifecycle() {
    BUFFER_RELEASES.store(0usize, Ordering::SeqCst);
    let mut backing_storage = [0u8; 1024];
    let mut backing = ActusBuffer {
        data: backing_storage.as_mut_ptr(),
        length: backing_storage.len(),
        capacity: backing_storage.len(),
    };
    let mut open_result = result_slot();
    let open_slot = slot_pointer(&mut open_result);
    unsafe { actus_region_open(open_slot, &mut backing, 1u64, 1024u64, 0u64, 1024u64) };
    assert_eq!(unsafe { result_discriminant(open_slot) }, 0u32);
    assert_eq!(BUFFER_RELEASES.load(Ordering::SeqCst), 1usize);
    let descriptor = unsafe {
        std::ptr::read_unaligned(
            open_slot.add(RegionAbiLayout::REGION_PAYLOAD_OFFSET).cast::<*mut u8>(),
        )
    };
    assert!(!descriptor.is_null());

    let mut source_storage = [42u8; 1];
    let source =
        ActusBuffer { data: source_storage.as_mut_ptr(), length: 1usize, capacity: 1usize };
    let mut write_result = result_slot();
    unsafe { actus_region_write(slot_pointer(&mut write_result), descriptor, 7u64, &source) };
    assert_eq!(unsafe { result_discriminant(slot_pointer(&mut write_result)) }, 0u32);

    let mut publish_result = result_slot();
    unsafe { actus_region_publish(slot_pointer(&mut publish_result), descriptor) };
    assert_eq!(unsafe { result_discriminant(slot_pointer(&mut publish_result)) }, 0u32);

    let mut destination_storage = [0u8; 1];
    let mut destination =
        ActusBuffer { data: destination_storage.as_mut_ptr(), length: 1usize, capacity: 1usize };
    let mut read_result = result_slot();
    unsafe {
        actus_region_read(slot_pointer(&mut read_result), descriptor, 7u64, &mut destination)
    };
    assert_eq!(unsafe { result_discriminant(slot_pointer(&mut read_result)) }, 0u32);
    assert_eq!(destination_storage, [42u8]);

    let mut cancel_result = result_slot();
    unsafe { actus_region_cancel(slot_pointer(&mut cancel_result), descriptor) };
    assert_eq!(unsafe { result_discriminant(slot_pointer(&mut cancel_result)) }, 0u32);

    let mut close_result = result_slot();
    unsafe { actus_region_close(slot_pointer(&mut close_result), descriptor) };
    assert_eq!(unsafe { result_discriminant(slot_pointer(&mut close_result)) }, 0u32);
    assert_eq!(unsafe { actus_region_drop(0x0000_0001_0000_0001u64) }, 0i32);
}
