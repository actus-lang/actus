use super::{ActusPath, ComponentRange, path_units};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ActusPathComponent {
    pub source: *const ActusPath,
    pub offset: i32,
    pub length: i32,
}

/// An `Option[PathComponent]` as a C function writes it into its result slot (REQ-FFI-0001): the
/// tag, 0 for `None` and 1 for `Some`, and the payload at its alignment.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ActusOptionalPathComponent {
    pub tag: u32,
    pub component: ActusPathComponent,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ActusPathComponents {
    pub source: *const ActusPath,
    pub offset: i32,
    pub limit: i32,
}

struct RawPath<'a> {
    path: *const ActusPath,
    bytes: &'a [u8],
    width: usize,
    windows: bool,
    units: usize,
}

#[unsafe(no_mangle)]
/// Writes the final parent component into the caller-provided result slot.
///
/// The hidden result slot is first in the C ABI, followed by the borrowed
/// `Path` pointer. The slot holds `None` when there is no parent or the path
/// metadata is invalid. No allocation or text conversion occurs.
///
/// # Safety
/// `path` must be null or point to a live validated path, and `output` must be
/// null or point to writable caller-owned descriptor storage.
pub unsafe extern "C" fn actus_path_parent(
    output: *mut ActusOptionalPathComponent,
    path: *const ActusPath,
) {
    unsafe { write_named_range(output, path, parent_range) }
}

#[unsafe(no_mangle)]
/// Writes the final file-name component into the caller-provided result slot.
///
/// # Safety
/// `path` must be null or point to a live validated path, and `output` must be
/// null or point to writable caller-owned descriptor storage.
pub unsafe extern "C" fn actus_path_file_name(
    output: *mut ActusOptionalPathComponent,
    path: *const ActusPath,
) {
    unsafe { write_named_range(output, path, file_name_range) }
}

#[unsafe(no_mangle)]
/// Writes the final file stem, excluding its final non-leading extension.
///
/// # Safety
/// `path` must be null or point to a live validated path, and `output` must be
/// null or point to writable caller-owned descriptor storage.
pub unsafe extern "C" fn actus_path_file_stem(
    output: *mut ActusOptionalPathComponent,
    path: *const ActusPath,
) {
    unsafe { write_named_range(output, path, stem_range) }
}

#[unsafe(no_mangle)]
/// Writes the final file extension without allocating or transcoding.
///
/// # Safety
/// `path` must be null or point to a live validated path, and `output` must be
/// null or point to writable caller-owned descriptor storage.
pub unsafe extern "C" fn actus_path_extension(
    output: *mut ActusOptionalPathComponent,
    path: *const ActusPath,
) {
    unsafe { write_named_range(output, path, extension_range) }
}

#[unsafe(no_mangle)]
/// Initializes a borrowed component iterator in the caller-provided slot.
///
/// # Safety
/// `path` must be null or point to a live validated path, and `output` must be
/// null or point to writable caller-owned iterator storage.
pub unsafe extern "C" fn actus_path_components(
    output: *mut ActusPathComponents,
    path: *const ActusPath,
) {
    let Some(raw) = (unsafe { raw_path(path) }) else { return };
    if output.is_null() {
        return;
    }
    unsafe {
        *output = ActusPathComponents { source: raw.path, offset: 0, limit: raw.units as i32 };
    }
}

#[unsafe(no_mangle)]
/// Advances a borrowed iterator and writes its next component into a slot.
///
/// # Safety
/// `iterator` must be null or point to writable iterator storage whose source
/// path remains live; `output` must be null or point to writable descriptor
/// storage.
pub unsafe extern "C" fn actus_path_next_component(
    output: *mut ActusOptionalPathComponent,
    iterator: *mut ActusPathComponents,
) {
    let component = unsafe { iterator.as_mut() }.and_then(advance);
    unsafe { write_component(output, component) }
}

/// Moves `state` behind its next component, which is the result.
fn advance(state: &mut ActusPathComponents) -> Option<ActusPathComponent> {
    let raw = unsafe { raw_path(state.source) }?;
    if state.limit < 0 || state.offset < 0 || state.offset > state.limit {
        return None;
    }
    let cursor = state.offset as usize * raw.width;
    let limit = (state.limit as usize).min(raw.units) * raw.width;
    let Some(range) = next_range(&raw, cursor, limit) else {
        state.offset = limit as i32;
        return None;
    };
    state.offset = (range.end / raw.width) as i32;
    component(&raw, range)
}

unsafe fn write_named_range(
    output: *mut ActusOptionalPathComponent,
    path: *const ActusPath,
    select: impl FnOnce(&RawPath<'_>) -> Option<ComponentRange>,
) {
    let raw = unsafe { raw_path(path) };
    let named = raw.and_then(|raw| select(&raw).and_then(|range| component(&raw, range)));
    unsafe { write_component(output, named) }
}

/// The component of `raw` at the bytes `range`, in the units of its platform.
fn component(raw: &RawPath<'_>, range: ComponentRange) -> Option<ActusPathComponent> {
    let offset = i32::try_from(range.start / raw.width).ok()?;
    let length = i32::try_from(range.end.checked_sub(range.start)? / raw.width).ok()?;
    Some(ActusPathComponent { source: raw.path, offset, length })
}

unsafe fn write_component(
    output: *mut ActusOptionalPathComponent,
    component: Option<ActusPathComponent>,
) {
    if output.is_null() {
        return;
    }
    let none = ActusPathComponent { source: std::ptr::null(), offset: 0, length: 0 };
    let tag = u32::from(component.is_some());
    unsafe {
        *output = ActusOptionalPathComponent { tag, component: component.unwrap_or(none) };
    }
}

unsafe fn raw_path(path: *const ActusPath) -> Option<RawPath<'static>> {
    let (buffer, platform) = unsafe { path_units(path) }.ok()?;
    let width = if platform == 0 { 1 } else { 2 };
    let length = unsafe { (*path).length as usize };
    let bytes = unsafe { std::slice::from_raw_parts(buffer.data, length * width) };
    let terminator = length * width;
    if platform == 0 {
        if unsafe { *buffer.data.add(terminator) } != 0 {
            return None;
        }
    } else if unsafe { *buffer.data.add(terminator) } != 0
        || unsafe { *buffer.data.add(terminator + 1) } != 0
    {
        return None;
    }
    if platform == 0 {
        super::validate_posix(bytes).ok()?;
    } else {
        let (pairs, _) = bytes.as_chunks::<2>();
        super::validate_windows_units(pairs.iter().map(|pair| u16::from_ne_bytes(*pair))).ok()?;
    }
    Some(RawPath { path, bytes, width, windows: platform == 1, units: length })
}

fn parent_range(raw: &RawPath<'_>) -> Option<ComponentRange> {
    let mut previous = None;
    let mut last = None;
    let mut cursor = 0;
    while let Some(range) = next_range(raw, cursor, raw.units * raw.width) {
        previous = last;
        last = Some(range);
        cursor = range.end;
    }
    previous
}

fn file_name_range(raw: &RawPath<'_>) -> Option<ComponentRange> {
    let mut cursor = 0;
    let mut last = None;
    while let Some(range) = next_range(raw, cursor, raw.units * raw.width) {
        last = Some(range);
        cursor = range.end;
    }
    last
}

fn stem_range(raw: &RawPath<'_>) -> Option<ComponentRange> {
    let file = file_name_range(raw)?;
    let dot = last_dot(raw, file)?;
    (dot > file.start).then_some(ComponentRange { start: file.start, end: dot })
}

fn extension_range(raw: &RawPath<'_>) -> Option<ComponentRange> {
    let file = file_name_range(raw)?;
    let dot = last_dot(raw, file)?;
    (dot > file.start && dot + raw.width < file.end)
        .then_some(ComponentRange { start: dot + raw.width, end: file.end })
}

fn last_dot(raw: &RawPath<'_>, file: ComponentRange) -> Option<usize> {
    let mut cursor = file.end;
    while cursor > file.start {
        cursor -= raw.width;
        if unit_at(raw, cursor) == b'.' as u16 {
            return Some(cursor);
        }
    }
    None
}

fn next_range(raw: &RawPath<'_>, mut cursor: usize, limit: usize) -> Option<ComponentRange> {
    while cursor < limit && is_separator(raw, cursor) {
        cursor += raw.width;
    }
    let start = cursor;
    while cursor < limit && !is_separator(raw, cursor) {
        cursor += raw.width;
    }
    (start < cursor).then_some(ComponentRange { start, end: cursor })
}

fn is_separator(raw: &RawPath<'_>, offset: usize) -> bool {
    let unit = unit_at(raw, offset);
    unit == b'/' as u16 || (raw.windows && unit == b'\\' as u16)
}

fn unit_at(raw: &RawPath<'_>, offset: usize) -> u16 {
    if raw.width == 1 {
        raw.bytes[offset] as u16
    } else {
        u16::from_ne_bytes([raw.bytes[offset], raw.bytes[offset + 1]])
    }
}
