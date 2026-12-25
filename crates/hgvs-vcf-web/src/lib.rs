//! The VCF reader and filter of hgvs.sh for a web page.
//!
//! This is WebAssembly behind a script, `hgvs-vcf.js`, which is what a page uses. The two talk
//! through one buffer: the script writes a question as JSON or a piece of the file, and reads the
//! answer. The module imports nothing, so it can't contact anything.

mod calls;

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
pub extern "C" fn room(length: usize) -> *mut u8 {
    SHARED.with_borrow_mut(|shared| {
        shared.room.clear();
        shared.room.resize(length, 0);
        shared.room.as_mut_ptr()
    })
}

/// Hand over what was written: a piece of the file, or else a question. Returns the length of the
/// answer.
#[expect(unsafe_code, reason = "The script finds the function by this name")]
#[unsafe(no_mangle)]
pub extern "C" fn call(is_piece: bool) -> usize {
    SHARED.with_borrow_mut(|shared| {
        let Shared {
            room,
            answer,
            calls,
        } = shared;
        *answer = if is_piece {
            calls.feed(room)
        } else {
            calls.call(room)
        };
        answer.len()
    })
}

/// Where the last answer starts.
#[expect(unsafe_code, reason = "The script finds the function by this name")]
#[unsafe(no_mangle)]
pub extern "C" fn answer() -> *const u8 {
    SHARED.with_borrow(|shared| shared.answer.as_ptr())
}
