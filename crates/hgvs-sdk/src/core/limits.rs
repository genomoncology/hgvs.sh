//! How to split a batch of lookups that held too much, for a client of your own.
//! The rules are in docs/decisions/how-does-a-batch-keep-several-requests-going.md.

use super::{BatchItem, Problem};

/// How many inputs to send at once, before the service has said how many it takes.
pub const FIRST_BATCH: usize = 25;

/// How many requests may be open at once with so many inputs in each. Fuller ones need fewer at once,
/// and more would crowd out the service's other callers.
pub fn open_requests(inputs: usize) -> usize {
    match inputs {
        ..=100 => 4,
        101..500 => 3,
        _ => 2,
    }
}

/// Limits on all the answers of one request together, so a smaller request gets further.
const SHARED_ROOM: [&str; 2] = ["max_reply_bytes", "max_request_ms"];

/// The longest wait before the next try, in milliseconds, unless the service asks for more.
const LONGEST_PAUSE: u64 = 60_000;

/// How long to wait after this many failed tries, in milliseconds. Twice as long each time, and not
/// the same for every page, so that they don't all come back at once.
pub fn pause(tries: u32, now: u64) -> u64 {
    let longest = (1_000 << tries.saturating_sub(1).min(6)).min(LONGEST_PAUSE);
    let half = longest / 2;
    half + now % half
}

/// Whether this input was refused only because the others in its request left no room or time.
pub fn had_no_room<T>(item: &BatchItem<T>) -> bool {
    let BatchItem::Error { error, .. } = item else {
        return false;
    };
    let details = error.details.as_ref();
    let dimension = details.and_then(|details| details.get("dimension")?.as_str());
    error.code == "limit_exceeded" && dimension.is_some_and(|name| SHARED_ROOM.contains(&name))
}

/// The most to send with an input that had no room among `sent`: as many as were answered, but at
/// most half, so that no input is sent more than a few times. One slow or long answer can take all
/// the room, so this doesn't fall below the first size or half in one step.
pub fn after_refusals(sent: usize, refused: usize) -> Option<usize> {
    let half = sent.div_ceil(2);
    (sent > 1 && refused > 0).then(|| (sent - refused).clamp(half.min(FIRST_BATCH), half))
}

/// The size to try next, when a request failed because it held too much.
pub fn smaller(status: Option<u16>, error: &Problem, sent: usize) -> Option<usize> {
    if sent < 2 {
        return None;
    }
    let half = sent.div_ceil(2);
    match (status, error.code.as_str()) {
        (_, "response_too_large") => Some(half),
        // Too much work for one deadline. The first size is known to be reasonable.
        (Some(504), _) | (_, "timeout") => (sent > FIRST_BATCH).then_some(FIRST_BATCH),
        (Some(413), _) | (None, "limit_exceeded") => {
            let detail = |name| error.details.as_ref().and_then(|details| details.get(name));
            match detail("dimension").and_then(|name| name.as_str()) {
                Some("max_batch_size") => detail("limit")
                    .and_then(serde_json::Value::as_u64)
                    .and_then(|most| usize::try_from(most).ok())
                    .filter(|most| (1..sent).contains(most))
                    .or(Some(half)),
                None | Some("max_body_bytes") => Some(half),
                Some(name) if SHARED_ROOM.contains(&name) => Some(half),
                // Fewer variants wouldn't help, as with a list of transcripts that is too long.
                Some(_) => None,
            }
        }
        _ => None,
    }
}
