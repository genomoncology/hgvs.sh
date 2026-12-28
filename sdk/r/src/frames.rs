//! Allocate each column once. Return to R between slices, even for one very long column.
use crate::convert::{OwnedValue, make_data_frame};
use hgvs_sh::vcf::{FrameColumn, Values};
use savvy::{
    OwnedIntegerSexp, OwnedListSexp, OwnedLogicalSexp, OwnedRealSexp, OwnedStringSexp, Result,
};
use serde_json::Value;
use std::collections::VecDeque;

pub(super) enum Answer {
    Object(Value),
    Frame(Vec<FrameColumn>, Vec<(&'static str, Vec<Value>)>),
}

pub(super) type Fill = Box<dyn FnMut() -> Result<Option<OwnedValue>>>;

fn slices<T: 'static, V: 'static>(
    values: Vec<T>,
    column: V,
    size: usize,
    put: impl Fn(&mut V, usize, T) -> Result<()> + 'static,
    wrap: fn(V) -> OwnedValue,
) -> Fill {
    let mut items = values.into_iter().enumerate();
    let mut target = Some(column);
    Box::new(move || {
        if let Some(col) = &mut target {
            for (i, value) in items.by_ref().take(size) {
                put(col, i, value)?;
            }
        }
        Ok(if items.len() == 0 {
            target.take().map(wrap)
        } else {
            None
        })
    })
}

macro_rules! column {
    ($v:expr, $type:ty, $kind:ident) => {{
        let col = <$type>::new($v.len())?;
        slices(
            $v,
            col,
            8192,
            |out, i, entry| match entry {
                Some(value) => out.set_elt(i, value),
                None => out.set_na(i),
            },
            OwnedValue::$kind,
        )
    }};
}

// A single budget for all levels, including arrays inside named lists.
// Keep parents protected until each child has been attached.
pub(super) fn json(value: Value) -> Fill {
    struct Items(Box<dyn ExactSizeIterator<Item = (Option<String>, Value)> + Send>);

    // Interrupting a large plan can leave hundreds of thousands of strings to
    // free on the Windows heap. Only owned JSON may leave the R thread.
    #[cfg(windows)]
    impl Drop for Items {
        fn drop(&mut self) {
            if self.0.len() > 1024 {
                let rest = std::mem::replace(&mut self.0, Box::new(std::iter::empty()));
                let _ = std::thread::Builder::new().spawn(move || drop(rest));
            }
        }
    }

    struct List {
        out: OwnedListSexp,
        index: usize,
        items: Items,
    }
    let mut stack = Vec::<List>::new();
    let mut next = Some(value);
    Box::new(move || {
        for _ in 0..1024 {
            let done = match next.take() {
                Some(Value::Array(items)) => {
                    stack.push(List {
                        out: OwnedListSexp::new(items.len(), false)?,
                        index: 0,
                        items: Items(Box::new(items.into_iter().map(|v| (None, v)))),
                    });
                    None
                }
                Some(Value::Object(items)) => {
                    stack.push(List {
                        out: OwnedListSexp::new(items.len(), true)?,
                        index: 0,
                        items: Items(Box::new(items.into_iter().map(|(k, v)| (Some(k), v)))),
                    });
                    None
                }
                Some(scalar) => Some(crate::convert::json_value_to_owned(scalar)?),
                None => stack.pop().map(|list| OwnedValue::List(list.out)),
            };
            let Some(parent) = stack.last_mut() else {
                return Ok(done);
            };
            if let Some(child) = done {
                parent.out.set_value(parent.index, child)?;
                parent.index += 1;
            }
            if let Some((name, value)) = parent.items.0.next() {
                if let Some(name) = name {
                    parent.out.set_name(parent.index, &name)?;
                }
                next = Some(value);
            }
        }
        Ok(None)
    })
}

pub(super) struct Transfer {
    out: OwnedListSexp,
    columns: VecDeque<Fill>,
    nrows: usize,
    index: usize,
}

impl Transfer {
    pub(super) fn frame(cols: Vec<FrameColumn>, lists: Vec<(&str, Vec<Value>)>) -> Result<Fill> {
        let count = lists.len() + cols.len() + cols.iter().filter(|c| !c.states.is_empty()).count();
        let mut result = Self {
            out: OwnedListSexp::new(count, true)?,
            columns: VecDeque::new(),
            nrows: 0,
            index: 0,
        };
        for col in cols {
            let state_name = col.state_name();
            result.out.set_name(result.columns.len(), &col.name)?;
            let fill = match col.values {
                Values::Integer(v) => {
                    result.nrows = v.len();
                    let col = OwnedIntegerSexp::new(v.len())?;
                    slices(
                        v,
                        col,
                        8192,
                        |out, i, value| match value {
                            Some(n) => out.set_elt(i, crate::convert::integer(n)?),
                            None => out.set_na(i),
                        },
                        OwnedValue::Integer,
                    )
                }
                Values::Number(v) => {
                    result.nrows = v.len();
                    column!(v, OwnedRealSexp, Real)
                }
                Values::Boolean(v) => {
                    result.nrows = v.len();
                    column!(v, OwnedLogicalSexp, Bool)
                }
                Values::Partners(v) => json(
                    serde_json::to_value(v)
                        .map_err(|e| savvy::Error::GeneralError(e.to_string()))?,
                ),
                Values::Text(v) => {
                    result.nrows = v.len();
                    let col = OwnedStringSexp::new(v.len())?;
                    slices(
                        v,
                        col,
                        8192,
                        |out, i, value| crate::convert::set_opt_str(out, i, value.as_deref()),
                        OwnedValue::String,
                    )
                }
            };
            result.columns.push_back(fill);
            if !col.states.is_empty() {
                result.out.set_name(result.columns.len(), &state_name)?;
                result
                    .columns
                    .push_back(column!(col.states, OwnedStringSexp, String));
            }
        }
        for (name, values) in lists {
            result.out.set_name(result.columns.len(), name)?;
            result.columns.push_back(json(Value::Array(values)));
        }
        let mut frame = Some(result);
        Ok(Box::new(move || {
            if let Some(result) = &mut frame {
                if result.step()? {
                    return frame.take().map(Self::finish).transpose();
                }
            }
            Ok(None)
        }))
    }

    fn step(&mut self) -> Result<bool> {
        if let Some(fill) = self.columns.front_mut() {
            if let Some(col) = fill()? {
                self.out.set_value(self.index, col)?;
                self.columns.pop_front();
                self.index += 1;
            }
        }
        Ok(self.columns.is_empty())
    }

    fn finish(self) -> Result<OwnedValue> {
        Ok(OwnedValue::List(make_data_frame(self.out, self.nrows)?))
    }
}
