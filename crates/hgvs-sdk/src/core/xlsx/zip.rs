//! Classic ZIP records shared by the sheet copier and the streaming writer.

use std::io;

fn size(n: impl TryInto<u32>) -> io::Result<[u8; 4]> {
    Ok(n.try_into().map_err(|_| too_large())?.to_le_bytes())
}

fn too_large() -> io::Error {
    super::limit("The Excel file is too large. Save as TSV instead.")
}

#[derive(Debug, Default)]
pub(crate) struct Part<'a> {
    pub name: &'a [u8],
    pub flags: u16,
    pub method: u16,
    pub time: [u16; 2],
    pub attributes: u32,
    pub crc: u32,
    pub packed: u64,
    pub unpacked: u64,
}

impl Part<'_> {
    fn sizes(&self, out: &mut Vec<u8>) -> io::Result<()> {
        out.extend(self.crc.to_le_bytes());
        out.extend(size(self.packed)?);
        out.extend(size(self.unpacked)?);
        Ok(())
    }

    fn header(&self, out: &mut Vec<u8>) -> io::Result<()> {
        out.extend([20, 0]);
        out.extend(self.flags.to_le_bytes());
        out.extend(self.method.to_le_bytes());
        for word in self.time {
            out.extend(word.to_le_bytes());
        }
        self.sizes(out)?;
        let length = u16::try_from(self.name.len()).map_err(|_| too_large())?;
        out.extend(length.to_le_bytes());
        out.extend([0, 0]);
        Ok(())
    }

    pub(crate) fn begin(&self, out: &mut Vec<u8>) -> io::Result<()> {
        out.extend(b"PK\x03\x04");
        self.header(out)?;
        out.extend(self.name);
        Ok(())
    }

    /// Bit 3 lets a stream give its sizes after the data, without seeking back to the header.
    pub(crate) fn descriptor(&self, out: &mut Vec<u8>) -> io::Result<()> {
        out.extend(b"PK\x07\x08");
        self.sizes(out)
    }
}

#[derive(Default, Debug)]
pub(crate) struct Directory {
    list: Vec<u8>,
    count: u16,
}

impl Directory {
    pub(crate) fn add(&mut self, part: &Part<'_>, start: u64) -> io::Result<()> {
        self.count = self.count.checked_add(1).ok_or_else(too_large)?;
        let list = &mut self.list;
        list.extend(b"PK\x01\x02");
        list.extend([20, 0]);
        part.header(list)?;
        list.extend([0; 6]);
        list.extend(part.attributes.to_le_bytes());
        list.extend(size(start)?);
        list.extend(part.name);
        Ok(())
    }

    pub(crate) fn finish(self, out: &mut Vec<u8>, start: u64) -> io::Result<()> {
        let length = size(self.list.len())?;
        out.extend(self.list);
        out.extend(b"PK\x05\x06\0\0\0\0");
        out.extend(self.count.to_le_bytes());
        out.extend(self.count.to_le_bytes());
        out.extend(length);
        out.extend(size(start)?);
        out.extend([0, 0]);
        Ok(())
    }
}
