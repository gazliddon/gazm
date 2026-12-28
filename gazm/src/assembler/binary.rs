#![forbid(unused_imports)]
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use thiserror::Error;

use crate::cpukind::Endianness;
use crate::error::GResult;

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub enum AccessType {
    ReadWrite,
    ReadOnly,
}

#[derive(Debug, PartialEq, Clone)]
pub struct BinRef {
    pub file: PathBuf,
    pub start: usize,
    pub size: usize,
    pub dest: usize,
}

use std::path::Path;

impl BinRef {
    pub fn new<F: AsRef<Path>>(file: F, range: std::ops::Range<usize>, dest: usize) -> Self {
        Self {
            file: file.as_ref().into(),
            dest,
            start: range.start,
            size: range.len(),
        }
    }
}

/// Structure that holds what should be in this memory physical range
#[derive(Debug, Clone)]
struct BinRefChunk {
    file: PathBuf,
    physical_range: std::ops::Range<usize>,
    ref_data: Vec<u8>,
}

/// The interval over which the first matching ROM (or gap) is unchanged.
#[derive(Debug, Clone, Default)]
struct ReferenceCursor {
    range: std::ops::Range<usize>,
    index: Option<usize>,
}

impl ReferenceCursor {
    fn expected<'a>(&mut self, refs: &'a [BinRefChunk], addr: usize) -> Option<(u8, &'a Path)> {
        if !self.range.contains(&addr) {
            self.seek(refs, addr);
        }
        let chunk = &refs[self.index?];
        Some((
            chunk.ref_data[addr - chunk.physical_range.start],
            &chunk.file,
        ))
    }

    // Earlier declarations win on overlap. Clip both ends of the cached
    // interval at earlier ROMs so backward seeks and patches work too.
    fn seek(&mut self, refs: &[BinRefChunk], addr: usize) {
        let mut start = 0;
        let mut end = usize::MAX;
        self.index = None;
        for (i, chunk) in refs.iter().enumerate() {
            let r = &chunk.physical_range;
            if addr < r.start {
                end = end.min(r.start);
            } else if addr >= r.end {
                start = start.max(r.end);
            } else {
                start = start.max(r.start);
                end = end.min(r.end);
                self.index = Some(i);
                break;
            }
        }
        self.range = start..end;
    }
}

#[derive(Debug, Clone)]
pub struct Binary {
    write_address: usize,
    range: Option<(usize, usize)>,
    pub data: Vec<u8>,
    write_offset: isize,
    watches: Vec<Watch>,
    access_type: AccessType,
    bin_refs: Vec<BinRefChunk>,
    reference: ReferenceCursor,
    unchecked_writes: Vec<MemoryLocation>,
    mismatches: Vec<ReferenceMismatch>,
    fail_on_reference_mismatch: bool,
    endian: Endianness,
}

impl Default for Binary {
    fn default() -> Self {
        Self::new(0x10000, AccessType::ReadWrite)
    }
}

#[derive(Clone)]
pub struct MemoryLocation {
    pub physical: usize,
    pub logical: usize,
}

impl std::fmt::Display for MemoryLocation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "physical: ${:05X} logical: ${:04X}",
            self.physical, self.logical
        )
    }
}

impl std::fmt::Debug for MemoryLocation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self}")
    }
}

#[derive(Clone)]
pub struct ReferenceMismatch {
    pub reference_file: PathBuf,
    pub addr: usize,
    pub logical_addr: usize,
    pub val: usize,
    pub expected: usize,
}

impl std::fmt::Debug for ReferenceMismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReferenceMismatch")
            .field("reference_file", &self.reference_file)
            .field("addr", &self.addr)
            .field("logical_addr", &self.logical_addr)
            .field("val", &self.val)
            .field("expected", &self.expected)
            .finish()
    }
}

impl std::fmt::Display for ReferenceMismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "reference {} differs at ${:04X}: generated ${:02X}, expected ${:02X}",
            self.reference_file.display(),
            self.logical_addr,
            self.val,
            self.expected
        )
    }
}

#[derive(Error, Debug, Clone)]
pub enum BinaryError {
    #[error("{0}")]
    DoesNotMatchReference(ReferenceMismatch),
    #[error("Tried to write to {0:X?}")]
    InvalidWriteAddress(usize),
    #[error("Value {val} does not fit into a {dest_type}")]
    DoesNotFit { dest_type: String, val: i64 },
    #[error("Hit watch location: {0}")]
    Halt(MemoryLocation),
    #[error("Write to read only memory: {0}")]
    IllegalWrite(MemoryLocation),
    #[error("Asked for zero bytes")]
    AskedForZeroBytes,
}

use num_traits::*;

pub trait BinWriter {
    fn write_byte(&mut self, val: u8) -> GResult<()>;
    fn write_word(&mut self, val: u16) -> GResult<()>;

    fn write_ibyte_checked<T>(&mut self, val: T) -> GResult<()>
    where
        T: PrimInt + FromPrimitive,
    {
        let lowest = T::from(-127).unwrap();
        let highest = T::from(127).unwrap();

        if val > highest || val < lowest {
            panic!()
        } else {
            self.write_byte(val.to_i8().unwrap() as u8)
        }
    }

    fn write_ubyte_checked<T>(&mut self, val: T) -> GResult<()>
    where
        T: PrimInt + FromPrimitive,
    {
        let highest = T::from(256).unwrap();

        if val > highest {
            panic!()
        } else {
            self.write_byte(val.to_u8().unwrap())
        }
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum WriteStatus {
    Checked,
    NoCheck,
}

#[derive(Debug, Clone)]
pub struct Watch {
    range: std::ops::Range<usize>,
}

impl Binary {
    pub fn get_mismatches(&self) -> Vec<ReferenceMismatch> {
        panic!()
    }

    /// Returns ranges from from -> current write
    /// ( logical_range, physical range )
    pub fn range_to_write_address(
        &self,
        pc: usize,
    ) -> (std::ops::Range<usize>, std::ops::Range<usize>) {
        let start = pc;
        let end = self.get_write_address();
        let phys_start = self.logical_to_physical(start);
        let phys_end = self.logical_to_physical(end);

        (start..end, phys_start..phys_end)
    }

    pub fn add_watch(&mut self, range: std::ops::Range<usize>) {
        self.watches.push(Watch { range })
    }

    pub fn add_bin_reference(&mut self, bin_ref: &BinRef, m: &[u8]) {
        self.add_reference_chunk(
            bin_ref.file.clone(),
            bin_ref.dest..bin_ref.dest + bin_ref.size,
            m.to_vec(),
        );
    }

    pub(super) fn add_reference_chunk(
        &mut self,
        file: PathBuf,
        physical_range: std::ops::Range<usize>,
        ref_data: Vec<u8>,
    ) {
        self.reference = ReferenceCursor::default();
        self.bin_refs.push(BinRefChunk {
            file,
            physical_range,
            ref_data,
        });
    }

    pub fn add_bin_references(&mut self, refs: &[(&BinRef, &[u8])]) {
        for (bin_ref, data) in refs {
            self.add_bin_reference(bin_ref, data)
        }
    }

    pub fn check_against_referece(&self) -> Vec<(usize, usize)> {
        let mut last = 0;
        let mut runs = vec![];
        let mut run: (usize, usize) = (0, 0);
        let mut add_err = |_addr, _a, _b| {
            if _addr as isize != (last + 1) {
                runs.push(run);
                run = (_addr, 1)
            } else {
                run.1 += 1;
            }
            last = _addr as isize;
        };

        let mut cursor = ReferenceCursor::default();
        for (addr, a) in self.data.iter().enumerate() {
            if let Some((b, _)) = cursor.expected(&self.bin_refs, addr) {
                if *a != b {
                    add_err(addr, a, b)
                }
            }
        }

        if run.1 != 0 {
            runs.push(run)
        }

        runs
    }

    pub fn new(size: usize, access_type: AccessType) -> Self {
        Self {
            write_address: 0,
            range: None,
            data: vec![0; size],
            write_offset: 0,
            watches: vec![],
            access_type,
            bin_refs: vec![],
            reference: ReferenceCursor::default(),
            unchecked_writes: vec![],
            mismatches: Default::default(),
            fail_on_reference_mismatch: true,
            endian: Endianness::Big,
        }
    }

    /// Set the byte order for multi-byte writes. The target CPU's
    /// endianness is applied when the output is created
    /// (`AsmOut::try_from`); the default is big-endian.
    pub fn set_endianness(&mut self, endian: Endianness) {
        self.endian = endian;
    }

    pub fn bump_write_address(&mut self, n: usize) {
        self.write_address += n;
    }

    /// In editor mode, retain the first reference mismatch and continue
    /// assembling so other diagnostics can still be reported.
    pub fn collect_reference_mismatches(&mut self) {
        self.fail_on_reference_mismatch = false;
    }

    pub fn reference_mismatches(&self) -> &[ReferenceMismatch] {
        &self.mismatches
    }

    pub fn get_write_address(&self) -> usize {
        self.write_address
    }

    pub fn get_write_address_with_offset(&self) -> usize {
        self.logical_to_physical(self.write_address)
    }

    pub fn get_write_offset(&self) -> isize {
        self.write_offset
    }

    pub fn set_write_address(&mut self, pc: usize, offset: isize) {
        self.write_address = pc;
        self.set_write_offset(offset)
    }
    pub fn skip(&mut self, skip: usize) {
        self.write_address += skip;
    }

    pub fn get_range(&self) -> Option<(usize, usize)> {
        self.range
    }

    pub fn set_write_offset(&mut self, offset: isize) {
        self.write_offset = offset
    }

    pub fn logical_to_physical(&self, addr: usize) -> usize {
        (addr as isize + self.write_offset) as usize
    }

    fn write_byte_check(
        &mut self,
        val: i64,
        r: std::ops::Range<i64>,
        dest_type: &str,
    ) -> Result<WriteStatus, BinaryError> {
        if r.contains(&val) {
            self.write_byte(val as u8)
        } else {
            Err(BinaryError::DoesNotFit {
                dest_type: dest_type.to_string(),
                val,
            })
        }
    }

    pub fn write_ibyte_check_size(&mut self, val: i64) -> Result<WriteStatus, BinaryError> {
        let x = 1 << 7;
        let r = -x..x;
        self.write_byte_check(val, r, "i8")
    }
    pub fn write_byte_check_size(&mut self, val: i64) -> Result<WriteStatus, BinaryError> {
        let bits = 8;
        let end = 1 << bits;
        let start = -(1 << (bits - 1));
        self.write_byte_check(val, start..end, "i8 or u8")
    }

    pub fn write_ubyte_check_size(&mut self, val: i64) -> Result<WriteStatus, BinaryError> {
        let x = 1 << 8;
        let r = 0..x;
        self.write_byte_check(val, r, "u8")
    }

    fn write_word_check(
        &mut self,
        val: i64,
        r: std::ops::Range<i64>,
        dest_type: &str,
    ) -> Result<WriteStatus, BinaryError> {
        if r.contains(&val) {
            self.write_word(val as u16)
        } else {
            Err(BinaryError::DoesNotFit {
                dest_type: dest_type.to_string(),
                val,
            })
        }
    }

    pub fn get_unchecked_writes(&self) -> Vec<MemoryLocation> {
        let mut x = self.unchecked_writes.clone();
        x.sort_by_key(|a| a.logical);
        x
    }

    pub fn write_iword_check_size(&mut self, val: i64) -> Result<WriteStatus, BinaryError> {
        let x = 1 << 15;
        let r = -x..x;
        self.write_word_check(val, r, "i16")
    }
    pub fn write_word_check_size(&mut self, val: i64) -> Result<WriteStatus, BinaryError> {
        let bits = 16;
        let end = 1 << bits;
        let start = -(1 << (bits - 1));
        self.write_word_check(val, start..end, "i16 or u16")
    }
    pub fn write_uword_check_size(&mut self, val: i64) -> Result<WriteStatus, BinaryError> {
        let x = 1 << 16;
        let r = 0..x;
        self.write_word_check(val, r, "u16")
    }

    fn write_long_check(
        &mut self,
        val: i64,
        r: std::ops::Range<i64>,
        dest_type: &str,
    ) -> Result<WriteStatus, BinaryError> {
        if r.contains(&val) {
            self.write_long(val as u32)
        } else {
            Err(BinaryError::DoesNotFit {
                dest_type: dest_type.to_string(),
                val,
            })
        }
    }

    pub fn write_ilong_check_size(&mut self, val: i64) -> Result<WriteStatus, BinaryError> {
        let x = 1i64 << 31;
        let r = -x..x;
        self.write_long_check(val, r, "i32")
    }
    pub fn write_long_check_size(&mut self, val: i64) -> Result<WriteStatus, BinaryError> {
        let bits = 32;
        let end = 1i64 << bits;
        let start = -(1i64 << (bits - 1));
        self.write_long_check(val, start..end, "i32 or u32")
    }
    pub fn write_ulong_check_size(&mut self, val: i64) -> Result<WriteStatus, BinaryError> {
        let x = 1i64 << 32;
        let r = 0..x;
        self.write_long_check(val, r, "u32")
    }

    fn write_quad_check(
        &mut self,
        val: i64,
        r: std::ops::RangeInclusive<i64>,
        dest_type: &str,
    ) -> Result<WriteStatus, BinaryError> {
        if r.contains(&val) {
            self.write_quad(val as u64)
        } else {
            Err(BinaryError::DoesNotFit {
                dest_type: dest_type.to_string(),
                val,
            })
        }
    }

    pub fn write_iquad_check_size(&mut self, val: i64) -> Result<WriteStatus, BinaryError> {
        self.write_quad_check(val, i64::MIN..=i64::MAX, "i64")
    }
    pub fn write_quad_check_size(&mut self, val: i64) -> Result<WriteStatus, BinaryError> {
        self.write_quad_check(val, i64::MIN..=i64::MAX, "i64 or u64")
    }
    pub fn write_uquad_check_size(&mut self, val: i64) -> Result<WriteStatus, BinaryError> {
        self.write_quad_check(val, i64::MIN..=i64::MAX, "u64")
    }

    pub fn get_write_location(&self) -> MemoryLocation {
        MemoryLocation {
            logical: self.get_write_address(),
            physical: self.get_write_address_with_offset(),
        }
    }

    fn write_byte_internal(&mut self, val: u8) -> Result<usize, BinaryError> {
        let loc = self.get_write_location();

        let physical = loc.physical;

        if self.access_type == AccessType::ReadOnly {
            return Err(BinaryError::IllegalWrite(loc));
        }

        if let Some((mut low, mut high)) = self.range {
            if physical < low {
                low = physical
            }

            if physical > high {
                high = physical
            }

            self.range = Some((low, high))
        } else {
            self.range = Some((physical, physical))
        }

        if physical >= self.data.len() {
            return Err(BinaryError::IllegalWrite(loc));
        }

        for r in &self.watches {
            if r.range.contains(&physical) {
                let x = BinaryError::Halt(loc);
                return Err(x);
            }
        }

        self.data[physical] = val;
        self.write_address += 1;
        Ok(physical)
    }

    pub fn write_byte(&mut self, val: u8) -> Result<WriteStatus, BinaryError> {
        // Capture the location *before* the write: write_byte_internal
        // advances the cursor, and the mismatch must name the byte being
        // written, not the next one.
        let loc = self.get_write_location();
        let physical = self.write_byte_internal(val)?;
        self.check_byte(loc, physical, val)?;
        Ok(WriteStatus::Checked)
    }

    fn check_byte(
        &mut self,
        loc: MemoryLocation,
        physical_address: usize,
        val: u8,
    ) -> Result<WriteStatus, BinaryError> {
        if let Some((expected, reference_file)) =
            self.reference.expected(&self.bin_refs, physical_address)
        {
            if expected != val {
                let mismatch = ReferenceMismatch {
                    reference_file: reference_file.to_path_buf(),
                    addr: loc.physical,
                    logical_addr: loc.logical,
                    val: val as usize,
                    expected: expected as usize,
                };

                if self.fail_on_reference_mismatch {
                    return Err(BinaryError::DoesNotMatchReference(mismatch));
                }

                // Once output has diverged, later addresses are not useful
                // reference diagnostics: one size change can shift all bytes.
                // Keep assembling, but report only the first mismatch.
                if self.mismatches.is_empty() {
                    self.mismatches.push(mismatch);
                }
                return Ok(WriteStatus::Checked);
            }
            // A later write that agrees with the reference undoes an
            // earlier divergence at the same address (patch-over layouts:
            // robotron's JAPDATA bytes are overwritten by RRELESE6's gap
            // fill).  Only a byte that is *still* wrong in the final image
            // is a real mismatch.
            let corrected = self
                .mismatches
                .first()
                .is_some_and(|first| first.addr == physical_address);
            if corrected {
                self.mismatches.clear();
            }
        }
        Ok(WriteStatus::Checked)
    }

    pub fn fill(&mut self, count: usize, byte: u8) -> Result<(), BinaryError> {
        let mut ret = Ok(());
        for _i in 0..count {
            let loc = self.get_write_location();
            let phys = self.write_byte_internal(byte)?;
            if let Err(e) = self.check_byte(loc, phys, byte) {
                ret = Err(e)
            }
        }
        ret
    }

    pub fn write_bytes(&mut self, bytes: &[u8]) -> Result<WriteStatus, BinaryError> {
        // Copy an entire value when there are no per-byte checks. Keep
        // the sequential path for partial writes and precise diagnostics.
        if !bytes.is_empty()
            && self.access_type != AccessType::ReadOnly
            && self.watches.is_empty()
            && self.bin_refs.is_empty()
        {
            let start = self.get_write_address_with_offset();
            if let Some(dest) = self
                .data
                .get_mut(start..)
                .and_then(|tail| tail.get_mut(..bytes.len()))
            {
                dest.copy_from_slice(bytes);
                let end = start + bytes.len() - 1;
                let (lo, hi) = self.range.unwrap_or((start, end));
                self.range = Some((lo.min(start), hi.max(end)));
                self.write_address += bytes.len();
                return Ok(WriteStatus::Checked);
            }
        }
        let mut did_check = WriteStatus::Checked;

        for b in bytes {
            let ch = self.write_byte(*b)?;
            if ch == WriteStatus::NoCheck {
                did_check = ch
            }
        }

        Ok(did_check)
    }

    pub fn get_bytes(&self, physical_address: usize, count: usize) -> Result<&[u8], BinaryError> {
        if count == 0 {
            Err(BinaryError::AskedForZeroBytes)
        } else {
            let r = physical_address..(physical_address + count);
            Ok(&self.data[r])
        }
    }

    pub fn get_bytes_range(&self, r: std::ops::Range<usize>) -> Result<&[u8], BinaryError> {
        if r.is_empty() {
            Err(BinaryError::AskedForZeroBytes)
        } else {
            Ok(&self.data[r])
        }
    }

    pub fn write_word(&mut self, val: u16) -> Result<WriteStatus, BinaryError> {
        let bytes = match self.endian {
            Endianness::Big => val.to_be_bytes(),
            Endianness::Little => val.to_le_bytes(),
        };
        self.write_bytes(&bytes)
    }

    pub fn write_long(&mut self, val: u32) -> Result<WriteStatus, BinaryError> {
        let bytes = match self.endian {
            Endianness::Big => val.to_be_bytes(),
            Endianness::Little => val.to_le_bytes(),
        };
        self.write_bytes(&bytes)
    }

    pub fn write_quad(&mut self, val: u64) -> Result<WriteStatus, BinaryError> {
        let bytes = match self.endian {
            Endianness::Big => val.to_be_bytes(),
            Endianness::Little => val.to_le_bytes(),
        };
        self.write_bytes(&bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_writes_track_physical_range_and_logical_pc() {
        let mut b = Binary::new(16, AccessType::ReadWrite);
        b.set_write_address(100, -90);
        b.write_word(0x1234).unwrap();
        assert_eq!(b.get_write_address(), 102);
        assert_eq!(&b.data[10..12], &[0x12, 0x34]);
        b.set_write_address(0, 2);
        b.write_long(1).unwrap();
        b.write_bytes(&[]).unwrap();
        assert_eq!(b.get_range(), Some((2, 11)));
        assert_eq!(b.get_write_address(), 4);
    }

    #[test]
    fn word_writes_stop_at_the_failing_byte() {
        let mut b = Binary::new(1, AccessType::ReadWrite);
        assert!(
            matches!(b.write_word(0x1234), Err(BinaryError::IllegalWrite(loc)) if loc.physical==1)
        );
        assert_eq!(b.data, [0x12]);
        assert_eq!(b.get_write_address(), 1);

        let mut b = Binary::new(2, AccessType::ReadWrite);
        b.add_watch(1..2);
        assert!(matches!(b.write_word(0x1234), Err(BinaryError::Halt(loc)) if loc.logical==1));
        assert_eq!(b.data, [0x12, 0]);

        let mut b = Binary::new(2, AccessType::ReadOnly);
        assert!(matches!(
            b.write_word(0x1234),
            Err(BinaryError::IllegalWrite(_))
        ));
        assert_eq!(b.get_write_address(), 0);

        let mut b = Binary::new(2, AccessType::ReadWrite);
        b.add_reference_chunk("ref.bin".into(), 0..2, vec![0x12, 0x35]);
        assert!(
            matches!(b.write_word(0x1234),Err(BinaryError::DoesNotMatchReference(m)) if m.addr==1)
        );
    }

    #[test]
    fn long_and_quad_are_big_endian() {
        let mut b = Binary::default();
        b.write_long_check_size(0x12345678).unwrap();
        b.write_quad_check_size(0x0123456789abcdef).unwrap();
        assert_eq!(&b.data[..4], &[0x12, 0x34, 0x56, 0x78]);
        assert_eq!(
            &b.data[4..12],
            &[0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef]
        );
    }

    #[test]
    fn long_range_checks() {
        let mut b = Binary::default();
        assert!(b.write_long_check_size(0x1_0000_0000).is_err());
        let mut b = Binary::default();
        assert!(b.write_ulong_check_size(-1).is_err());
        let mut b = Binary::default();
        assert!(b.write_ulong_check_size(0x1_0000_0000).is_err());
        let mut b = Binary::default();
        assert!(b.write_ilong_check_size(-0x8000_0001).is_err());
        let mut b = Binary::default();
        b.write_ulong_check_size(0xffff_ffff).unwrap();
        b.write_ilong_check_size(-1).unwrap();
    }

    #[test]
    fn quad_accepts_full_i64_range() {
        let mut b = Binary::default();
        b.write_quad_check_size(i64::MIN).unwrap();
        b.write_quad_check_size(i64::MAX).unwrap();
    }

    #[test]
    fn little_endian_writes_are_reversed() {
        let mut b = Binary::default();
        b.set_endianness(Endianness::Little);
        b.write_word_check_size(0x1234).unwrap();
        b.write_long_check_size(0x12345678).unwrap();
        b.write_quad_check_size(0x0123456789abcdef).unwrap();
        assert_eq!(&b.data[..2], &[0x34, 0x12]);
        assert_eq!(&b.data[2..6], &[0x78, 0x56, 0x34, 0x12]);
        assert_eq!(
            &b.data[6..14],
            &[0xef, 0xcd, 0xab, 0x89, 0x67, 0x45, 0x23, 0x01]
        );
    }

    #[test]
    fn default_is_big_endian() {
        let mut b = Binary::default();
        b.write_word_check_size(0x1234).unwrap();
        assert_eq!(&b.data[..2], &[0x12, 0x34]);
    }

    #[test]
    fn cached_ranges_follow_declaration_order_in_both_directions() {
        let mut b = Binary::new(32, AccessType::ReadWrite);
        // Put the narrow ROM first. The later ROM spans both sides of it.
        b.add_reference_chunk("first".into(), 8..12, vec![1; 4]);
        b.add_reference_chunk("second".into(), 4..16, vec![2; 12]);
        b.add_reference_chunk("third".into(), 16..20, vec![3; 4]);
        let mut expected = [0; 24];
        expected[4..16].fill(2);
        expected[8..12].fill(1);
        expected[16..20].fill(3);
        b.write_bytes(&expected).unwrap();
        for addr in (0..24).rev() {
            b.set_write_address(addr, 0);
            b.write_byte(expected[addr]).unwrap();
        }
        assert!(b.check_against_referece().is_empty());

        b.set_write_address(0x1006, -0x1000);
        let err = b.write_bytes(&[2, 2, 2, 2]).unwrap_err();
        let BinaryError::DoesNotMatchReference(mismatch) = err else {
            panic!("wrong error: {err:?}");
        };
        assert_eq!(mismatch.reference_file, Path::new("first"));
        assert_eq!((mismatch.addr, mismatch.logical_addr), (8, 0x1008));
        assert_eq!((mismatch.expected, mismatch.val), (1, 2));
        assert_eq!(b.get_write_address(), 0x1009);
        assert_eq!(b.data[9], 1);
    }

    #[test]
    fn adding_reference_invalidates_a_cached_gap() {
        let mut b = Binary::new(16, AccessType::ReadWrite);
        b.add_reference_chunk("low".into(), 0..2, vec![1; 2]);
        b.set_write_address(8, 0);
        b.write_byte(0).unwrap();
        b.add_reference_chunk("high".into(), 8..10, vec![2; 2]);
        assert!(
            matches!(b.write_byte(0), Err(BinaryError::DoesNotMatchReference(m)) if m.addr == 9)
        );
    }

    #[test]
    fn matching_word_clears_an_editor_mismatch() {
        let mut b = Binary::new(8, AccessType::ReadWrite);
        b.add_reference_chunk("ref".into(), 0..4, vec![1, 2, 3, 4]);
        b.collect_reference_mismatches();
        b.write_bytes(&[1, 0, 3, 4]).unwrap();
        assert_eq!(b.reference_mismatches()[0].addr, 1);
        b.set_write_address(0, 0);
        b.write_bytes(&[1, 2]).unwrap();
        assert!(b.reference_mismatches().is_empty());
    }

    #[test]
    fn overwrite_matching_reference_clears_mismatch() {
        // robotron-style patch-over layout: JAPDATA's divergent byte at
        // $26B7 is overwritten by RRELESE6's gap fill with the
        // reference-correct value.  A reference mismatch should only
        // report bytes that are *still* wrong in the final image, so the
        // corrected write must clear the recorded mismatch.
        let mut b = Binary::new(0x4000, AccessType::ReadWrite);
        b.collect_reference_mismatches(); // editor mode: keep assembling
        let reference = vec![0x55u8; 16];
        b.add_bin_reference(
            &BinRef::new("rom03.bin", 0x2000..0x2010, 0x2000),
            &reference,
        );

        // Divergent intermediate write (like JAPDATA's `FCB $65`).
        b.set_write_address(0x2007, 0);
        b.write_byte(0x65).unwrap();
        assert_eq!(
            b.reference_mismatches().len(),
            1,
            "divergent write recorded"
        );
        assert_eq!(b.reference_mismatches()[0].val, 0x65);
        assert_eq!(b.reference_mismatches()[0].expected, 0x55);

        // Later write to the same address agrees with the reference
        // (like RRELESE6's gap fill): the mismatch is corrected.
        b.set_write_address(0x2007, 0);
        b.write_byte(0x55).unwrap();
        assert_eq!(
            b.reference_mismatches().len(),
            0,
            "a write matching the reference clears the recorded mismatch"
        );

        // An uncorrected divergence still reports against the final byte.
        b.set_write_address(0x2008, 0);
        b.write_byte(0x66).unwrap();
        assert_eq!(b.reference_mismatches().len(), 1);
        assert_eq!(b.reference_mismatches()[0].addr, 0x2008);
        assert_ne!(b.data[0x2008], reference[8]);
    }
}
