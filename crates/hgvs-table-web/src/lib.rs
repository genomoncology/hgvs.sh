//! The table check of hgvs.sh for a web page.
//!
//! This is WebAssembly behind a script, `hgvs-table.js`, which is what a page uses. The two talk
//! through one buffer: the script writes the file or a question as JSON, and reads the answer. The
//! module imports nothing, so it can't contact anything. It says what to send, and the page sends
//! it.

mod calls;
mod lookups;
mod plan;
mod results;
mod session;

pub use calls::Calls;
use std::cell::RefCell;

#[derive(Default)]
struct Shared {
    /// What the script writes.
    room: Vec<u8>,
    /// What it reads.
    answer: String,
    calls: Calls,
}

thread_local!(static SHARED: RefCell<Shared> = RefCell::default());

/// Where the script may write `length` bytes, for the next call.
#[expect(unsafe_code, reason = "The script finds the function by this name")]
#[unsafe(no_mangle)]
pub extern "C" fn table_room(length: usize) -> *mut u8 {
    SHARED.with_borrow_mut(|shared| {
        shared.room.clear();
        shared.room.resize(length, 0);
        shared.room.as_mut_ptr()
    })
}

/// Hand over what was written: the file, or else a question. Returns the length of the answer.
#[expect(unsafe_code, reason = "The script finds the function by this name")]
#[unsafe(no_mangle)]
pub extern "C" fn table_call(is_file: bool) -> usize {
    SHARED.with_borrow_mut(|shared| {
        let Shared {
            room,
            answer,
            calls,
        } = shared;
        *answer = if is_file {
            calls.take(std::mem::take(room))
        } else {
            calls.call(room)
        };
        answer.len()
    })
}

/// Where the last answer starts.
#[expect(unsafe_code, reason = "The script finds the function by this name")]
#[unsafe(no_mangle)]
pub extern "C" fn table_answer() -> *const u8 {
    SHARED.with_borrow(|shared| shared.answer.as_ptr())
}

/// Where the finished file starts. Its length is in the answer that says that it is finished.
#[expect(unsafe_code, reason = "The script finds the function by this name")]
#[unsafe(no_mangle)]
pub extern "C" fn table_file() -> *const u8 {
    SHARED.with_borrow(|shared| shared.calls.file().as_ptr())
}
