# How does a batch keep several requests going at once?

**Answer:** One queue in the Rust client serves the command and every language package, under these rules.

1. `parallel` sets how many requests one batch call may have open, from 1 to 64. It is set like every other setting. Left alone, it is 4 while the service takes up to 100 variants in a request, 3 up to 499 and 2 from 500. With a `batch_size` of your own it is 4.
2. With 1, a batch is fetched only when its first row is needed.
3. Above 1, the client reads ahead by at most that many batches, so a slow reader stops the requests and memory stays flat. A pipe is read ahead like a file while it has bytes to give. When it has none, finished answers go out first, because its producer may be waiting. Counting a file for the progress total is a separate read.
4. Outcomes keep the order of the input, duplicates included, whichever request answers first. A batch that is about to end with fewer outcomes than inputs fails instead.
5. When a request fails, every row before it comes out, then that failure, then nothing. Later answers are dropped and no new request starts.
6. When the service says to wait, no new request of that call starts before that time.
7. Ctrl-C, a closed pipe, a dropped iterator and each language's way to cancel stop new requests, close open sockets and return at once. A thread still looking up a name or connecting ends by itself and sends nothing more.
8. In the Rust SDK, a single lookup sends one request and starts no thread. The command and the other packages use a helper thread, so they can return at once.
9. Requests start at 25 variants. When a job fills as many requests as it may have open, and at least two, the last of them waits. The client asks `/info` for the service's limits in its place, then fills each request up to them, with at most 1,000 variants. It asks once and remembers the answer. A service that doesn't say, or takes more than five seconds, gets 25.
10. A request goes out when it is full or when its first row has waited 0.25 seconds, whichever comes first. That holds for the command and for every stream. A language's iterator can't be interrupted, so there the client looks at the time after each row arrives. A file on disk is read faster than requests fill, so there the client doesn't look. The exception is a VCF row that needs no lookup, for example one that a filter drops, because a long run of those can make the last kept row wait.
11. A request that proves too large for the service, for the client's reply limit of 8 MiB or for the time allowed is sent again in smaller parts, and later requests stay smaller.
12. A person's own `parallel` and `batch_size` always win. A `batch_size` is sent as given, even above 1,000. The client then never asks and never splits, and the service's refusal of that size is an error that gives its reason.
13. The service limits how large one reply may grow and how long one request may work, and refuses each variant that didn't fit in its place (`limit_exceeded`, for `max_reply_bytes` or `max_request_ms`). The client keeps the other answers and sends the refused variants again, with at most half as many in a request each time, so none is sent more than a few times. A variant refused alone keeps its refusal. Once a smaller request has helped, later ones stay as small. That holds with a `batch_size` of your own too, except that later requests keep your size. With retries off, the refusals stay as they are.

**Why:** Over a network, a big job sent one batch at a time spends most of its time waiting. At 50 ms a request and 25 variants a batch, a million variants wait 33 minutes. Product decision, December 19, 2026.

**Why fuller requests, and fewer of them:** Two requests of 500 carry ten times what four of 25 do, so they need less waiting. More at once would crowd out the service's other callers. Asking costs one round trip. Four requests of 25 already bring back 100 variants in one, so a smaller job would lose by asking. A longer job loses at most one round trip, when the service takes no more than 25.

**Why only once it has helped:** A single variant can be too long to fit in any reply. Its refusal says nothing about the others, so it doesn't make their requests smaller.

**Why 0.25 seconds:** With 1,000 in a request, a row every 10 ms would wait 10 seconds for the request to fill. At that pace 25 rows take 0.25 seconds, as they did when 25 was the most, so no row waits longer than before. A shorter wait would send a slow input almost row by row.

**Why at most 1,000:** Decoded answers wait in memory for their turn. With 10,000 in a request, a job used about 70 MiB instead of 10 and was no faster. Product decision, December 21, 2026.
