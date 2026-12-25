//! One chunk of a batch, and what is still missing from its answer.
//! The rules are in docs/decisions/how-does-a-batch-keep-several-requests-going.md.
use super::{
    Client, limits,
    queue::{Answer, Fetch},
};
use crate::BatchItem;
use std::collections::VecDeque;

enum Row<T> {
    /// An input to send. Once refused for want of room, it goes in a request of at most this many.
    Waiting(String, Option<usize>),
    /// An outcome that waits for the rows before it.
    Done(BatchItem<T>),
}

pub(super) struct Chunk<T> {
    rows: VecDeque<Row<T>>,
    /// Send an input again when the service had no room for it. Off for a person who wants no
    /// retries, and inside a callback, whose own queue does it.
    resend: bool,
}

impl<T> Chunk<T> {
    pub(super) fn new(inputs: Vec<String>, resend: bool) -> Self {
        let rows = inputs.into_iter().map(|input| Row::Waiting(input, None));
        Self {
            rows: rows.collect(),
            resend,
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The next outcomes in order, after as many requests as they take. None at the end.
    pub(super) fn fetch_next(&mut self, client: &Client, fetch: &Fetch<T>) -> Option<Answer<T>> {
        loop {
            let done = self.take_done();
            if !done.is_empty() {
                return Some(Ok(done));
            }
            let (places, part) = self.next_part(client);
            if part.is_empty() {
                return None;
            }
            // A caller's own batch size is used as given.
            let is_own = client.batch_size.is_some();
            let answer = if is_own {
                fetch(client, &part)
            } else {
                fetch(&client.for_one_request(part.len()), &part)
            };
            match answer {
                Ok(items) if items.len() == places.len() => self.place(client, &places, items),
                // An outcome is missing. The queue counts them, and ends the batch with a failure.
                Ok(items) => {
                    self.rows.clear();
                    return Some(Ok(items));
                }
                Err(failure) => {
                    let smaller = limits::smaller(&failure, part.len()).filter(|_| !is_own);
                    let Some(size) = smaller else {
                        self.rows.clear();
                        return Some(Err(failure));
                    };
                    client.note_limits(size, None);
                }
            }
        }
    }

    fn take_done(&mut self) -> Vec<BatchItem<T>> {
        let mut done = Vec::new();
        while let Some(row) = self.rows.pop_front() {
            match row {
                Row::Done(item) => done.push(item),
                Row::Waiting(..) => {
                    self.rows.push_front(row);
                    break;
                }
            }
        }
        done
    }

    /// The first inputs still waiting, and their places in the chunk.
    fn next_part(&self, client: &Client) -> (Vec<usize>, Vec<String>) {
        let mut most = match client.batch_size {
            Some(_) => self.rows.len(),
            None => client.request_size(),
        };
        let (mut places, mut part) = (Vec::new(), Vec::new());
        for (place, row) in self.rows.iter().enumerate() {
            let Row::Waiting(input, size) = row else {
                continue;
            };
            most = most.min(size.unwrap_or(most));
            if part.len() >= most {
                break;
            }
            places.push(place);
            part.push(input.clone());
        }
        (places, part)
    }

    /// Keep each outcome, except those to ask for again in a smaller request.
    fn place(&mut self, client: &Client, places: &[usize], items: Vec<BatchItem<T>>) {
        let sent = items.len();
        let refused = items.iter().filter(|item| limits::had_no_room(item));
        let smaller = limits::after_refusals(sent, refused.count()).filter(|_| self.resend);
        for (&place, item) in places.iter().zip(items) {
            let Some(row) = self.rows.get_mut(place) else {
                continue;
            };
            let no_room = limits::had_no_room(&item);
            let item = client.reword(item);
            match row {
                Row::Waiting(_, size) if no_room && smaller.is_some() => *size = smaller,
                Row::Waiting(_, size) => {
                    // The smaller request helped, so the rest of the job sends no more than that.
                    // An answer that never fits says nothing about the others.
                    if let Some(size) = *size
                        && !no_room
                        && client.batch_size.is_none()
                    {
                        client.note_limits(size, None);
                    }
                    *row = Row::Done(item);
                }
                Row::Done(_) => {}
            }
        }
    }
}
