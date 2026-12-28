//! Finding the XMP packet in a MOV/MP4 file by walking box headers.
//!
//! Adobe's XMP Toolkit reads XMP by parsing the whole movie header, sample tables included,
//! which took about 55 ms per clip: a folder scan of 1254 videos ran over a minute. The
//! packet itself sits in one known place, so this reads the box headers on the way there
//! and the packet, a handful of small reads. Writing still goes through the toolkit.
//!
//! Where the toolkit puts XMP: QuickTime files (`qt  ` brand) in `moov/udta/XMP_`, other
//! ISO media files in a top-level `uuid` box with the XMP UUID.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

/// UUID of the top-level box holding XMP in ISO media files (XMP Specification, part 3).
pub(super) const XMP_UUID: [u8; 16] = [
    0xBE, 0x7A, 0xCF, 0xCB, 0x97, 0xA9, 0x42, 0xE8, 0x9C, 0x71, 0x99, 0x94, 0x91, 0xE3, 0xAF, 0xAC,
];

/// A packet larger than this is not XMP frename wrote; leave such files to the toolkit.
const MAX_PACKET: u64 = 16 * 1024 * 1024;

/// Top-level box types a MOV/MP4 file can start with. Anything else is not one, whatever
/// its extension says.
const FIRST_BOXES: [&[u8; 4]; 7] = [
    b"ftyp", b"moov", b"mdat", b"wide", b"free", b"skip", b"pnot",
];

/// The XMP packet of a MOV/MP4 file: `Some(None)` when the file has none, `None` when this
/// reader cannot tell (not a MOV/MP4, or a layout it does not understand), in which case
/// the caller asks the toolkit.
pub(super) fn find_xmp_packet(path: &Path) -> Option<Option<String>> {
    if !is_movie(path) {
        return None;
    }
    scan(path).ok().flatten()
}

/// Whether the file is named as a MOV/MP4 (`.mov`, `.mp4`, `.m4v`, any case).
pub(super) fn is_movie(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "mov" | "mp4" | "m4v"))
}

/// Whether the file is named MOV/MP4 but does not start with a box one can start with: its
/// content is not a movie (all zeros after a download that did not finish, for one). The
/// toolkit then reports no handler, as for a format that cannot hold XMP at all.
pub(super) fn is_damaged(path: &Path) -> bool {
    is_movie(path) && content_is_not_a_movie(path)
}

/// Whether the file is named MOV/MP4 but does not hold both a whole movie header and whole media
/// data: a copy that did not finish. It can be read when the header is at its start, but the
/// toolkit cannot write into it. What follows the two does not matter (a download's leftovers).
/// A file that cannot be read is not cut short, just unavailable.
pub(super) fn is_cut_short(path: &Path) -> bool {
    let missing = || -> io::Result<bool> {
        let mut file = File::open(path)?;
        let len = file.metadata()?.len();
        let (mut pos, mut header, mut media) = (0, false, false);
        while !(header && media) {
            match read_header(&mut file, pos, len) {
                Ok(Some(b)) => {
                    header |= &b.kind == b"moov";
                    media |= &b.kind == b"mdat";
                    pos = b.end;
                }
                Ok(None) => return Ok(true),
                Err(e) if e.kind() == io::ErrorKind::InvalidData => return Ok(true),
                Err(e) => return Err(e),
            }
        }
        Ok(false)
    };
    is_movie(path) && missing().unwrap_or(false)
}

/// Whether the movie header (`moov`) has to stay where it is, so that XMP cannot go into the file.
/// The toolkit keeps the XMP of a QuickTime file in the header, and moves the larger header to
/// the end of the file. In a fragmented file (OBS records them) the header must come before the
/// first fragment (`moof`): behind it, other programs cannot open the video any more (#795).
///
/// XMP another program has put into such a header is not read either: frename could not change it.
/// The file's name does not matter.
pub(super) fn header_must_stay(path: &Path) -> bool {
    fragmented_behind_header(path, true)
}

/// Whether the file, of any brand, is fragmented with its header in front. In an mp4 the XMP has
/// a box of its own, but a copyright in it goes into the header too (#800).
pub(super) fn is_fragmented(path: &Path) -> bool {
    fragmented_behind_header(path, false)
}

/// Whether a movie header stands before the first fragment. The answer is known there, so the
/// thousands of fragments after it are not read, and a file cut short later counts too.
/// `quicktime_only`: a file of another brand is not looked at further.
fn fragmented_behind_header(path: &Path, quicktime_only: bool) -> bool {
    let before_a_fragment = || -> io::Result<bool> {
        let mut file = File::open(path)?;
        let len = file.metadata()?.len();
        let (mut pos, mut header) = (0, false);
        while let Some(b) = read_header(&mut file, pos, len)? {
            match &b.kind {
                // A brand of its own. A file without this box in front counts as QuickTime: the
                // toolkit takes it for an old movie, whatever its first box is.
                b"ftyp" if pos == 0 && quicktime_only && !has_quicktime_brand(&mut file, &b)? => {
                    return Ok(false)
                }
                b"moov" => header = true,
                b"moof" => return Ok(header),
                _ => {}
            }
            pos = b.end;
        }
        Ok(false)
    };
    before_a_fragment().unwrap_or(false)
}

/// Whether `ftyp` names QuickTime as the file's brand or as one it is compatible with. The
/// toolkit goes by the compatible brands.
fn has_quicktime_brand(file: &mut File, ftyp: &BoxHeader) -> io::Result<bool> {
    // The brand, its version (four bytes that are no brand), then the compatible brands.
    let brands = read_bytes(file, ftyp.payload, ftyp.len().min(1024) as usize)?;
    Ok(brands.as_chunks::<4>().0.contains(b"qt  "))
}

/// Whether the file does not start with a box a MOV/MP4 can start with, whatever its name.
/// A file that cannot be opened is not damaged, just unavailable.
pub(super) fn content_is_not_a_movie(path: &Path) -> bool {
    let first = File::open(path).and_then(|mut file| {
        let len = file.metadata()?.len();
        read_header(&mut file, 0, len)
    });
    matches!(first, Ok(None)) || matches!(first, Ok(Some(b)) if !FIRST_BOXES.contains(&&b.kind))
}

fn scan(path: &Path) -> io::Result<Option<Option<String>>> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let Some(first) = read_header(&mut file, 0, len)? else {
        return Ok(None);
    };
    if !FIRST_BOXES.contains(&&first.kind) {
        return Ok(None);
    }

    let mut quicktime = false;
    let mut in_uuid = None;
    let mut in_udta = None;
    let mut pos = 0;
    while let Some(b) = read_header(&mut file, pos, len)? {
        match &b.kind {
            b"ftyp" if b.len() >= 4 => {
                quicktime = &read_bytes(&mut file, b.payload, 4)?[..] == b"qt  "
            }
            b"uuid" if b.len() >= 16 => {
                if read_bytes(&mut file, b.payload, 16)? == XMP_UUID {
                    in_uuid = Some(read_packet(&mut file, b.payload + 16, b.end)?);
                }
            }
            b"moov" => in_udta = find_in_moov(&mut file, &b)?.or(in_udta),
            _ => {}
        }
        pos = b.end;
    }
    let packet = if quicktime {
        in_udta.or(in_uuid)
    } else {
        in_uuid.or(in_udta)
    };
    Ok(Some(packet))
}

/// `moov/udta/XMP_`, if present.
fn find_in_moov(file: &mut File, moov: &BoxHeader) -> io::Result<Option<String>> {
    let mut pos = moov.payload;
    while let Some(child) = read_header(file, pos, moov.end)? {
        if &child.kind == b"udta" {
            let mut inner = child.payload;
            while let Some(entry) = read_header(file, inner, child.end)? {
                if &entry.kind == b"XMP_" {
                    return read_packet(file, entry.payload, entry.end).map(Some);
                }
                inner = entry.end;
            }
        }
        pos = child.end;
    }
    Ok(None)
}

/// A box: its type, where its payload starts and where it ends (absolute offsets).
#[derive(Debug)]
pub(super) struct BoxHeader {
    pub(super) kind: [u8; 4],
    pub(super) payload: u64,
    pub(super) end: u64,
}

impl BoxHeader {
    fn len(&self) -> u64 {
        self.end - self.payload
    }
}

/// The box header at `pos`, or `None` once fewer than 8 bytes are left before `limit`.
/// A header that points outside its parent is invalid data.
pub(super) fn read_header(file: &mut File, pos: u64, limit: u64) -> io::Result<Option<BoxHeader>> {
    if pos.saturating_add(8) > limit {
        return Ok(None);
    }
    let head = read_bytes(file, pos, 8)?;
    let size = u32::from_be_bytes([head[0], head[1], head[2], head[3]]);
    let kind = [head[4], head[5], head[6], head[7]];
    let (payload, end) = match size {
        0 => (pos + 8, limit),
        1 => {
            let large = read_bytes(file, pos + 8, 8)?;
            let large = u64::from_be_bytes(large.try_into().map_err(|_| invalid())?);
            (pos + 16, pos.checked_add(large).ok_or_else(invalid)?)
        }
        n => (pos + 8, pos + u64::from(n)),
    };
    if end < payload || end > limit {
        return Err(invalid());
    }
    Ok(Some(BoxHeader { kind, payload, end }))
}

fn read_packet(file: &mut File, start: u64, end: u64) -> io::Result<String> {
    let len = end - start;
    if len > MAX_PACKET {
        return Err(invalid());
    }
    let bytes = read_bytes(file, start, len as usize)?;
    // Packets are padded with spaces or NULs so they can grow in place.
    let text = String::from_utf8_lossy(&bytes);
    Ok(text.trim_end_matches(['\0', ' ', '\n', '\r']).to_string())
}

pub(super) fn read_bytes(file: &mut File, pos: u64, len: usize) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(pos))?;
    let mut buf = vec![0; len];
    file.read_exact(&mut buf)?;
    Ok(buf)
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "malformed MOV/MP4 box")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A file in the test's folder `dir` (from `fresh_dir`, once per test).
    fn temp_file(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, bytes).expect("write");
        path
    }

    #[test]
    fn a_movie_of_zeros_is_damaged() {
        let dir = crate::test_support::fresh_dir("bmff-damaged");
        assert!(is_damaged(&temp_file(&dir, "zeros.mp4", &[0; 4096])));
        assert!(is_damaged(&temp_file(&dir, "empty.mov", &[])));
    }

    #[test]
    fn a_real_movie_or_another_format_is_not_damaged() {
        let clip = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny.mov");
        assert!(!is_damaged(&clip));
        let dir = crate::test_support::fresh_dir("bmff-fine");
        assert!(!is_damaged(&temp_file(&dir, "zeros.txt", &[0; 4096])));
        assert!(!is_damaged(Path::new("C:/no/such/file.mp4")));
    }

    #[test]
    fn half_a_movie_is_cut_short_and_a_whole_one_is_not() {
        let clip = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny.mov");
        let whole = std::fs::read(&clip).expect("fixture");
        let dir = crate::test_support::fresh_dir("bmff-cut-short");
        // The header is at the end: the first cut falls into the picture data, the second between
        // that and the header.
        assert!(is_cut_short(&temp_file(&dir, "early.mov", &whole[..400])));
        let half = &whole[..whole.len() / 2];
        assert!(is_cut_short(&temp_file(&dir, "half.mov", half)));
        assert!(!is_cut_short(&temp_file(&dir, "half.txt", half)));
        assert!(!is_cut_short(&clip));
        let mut leftovers = whole.clone();
        leftovers.extend_from_slice(&1_000_000u32.to_be_bytes());
        leftovers.extend_from_slice(b"junk");
        assert!(!is_cut_short(&temp_file(&dir, "leftovers.mov", &leftovers)));
        assert!(!is_cut_short(Path::new("C:/no/such/file.mp4")));
    }

    /// A box of `kind` around `payload`.
    fn boxed(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let size = u32::try_from(payload.len() + 8).expect("a small box");
        [&size.to_be_bytes()[..], kind, payload].concat()
    }

    /// #795: only a QuickTime header that stands before a fragment must stay there.
    #[test]
    fn the_header_must_stay_before_the_fragments_of_a_quicktime_file() {
        let dir = crate::test_support::fresh_dir("bmff-header-must-stay");
        let quicktime = &boxed(b"ftyp", b"qt  \0\0\0\0qt  ")[..];
        let also_quicktime = &boxed(b"ftyp", b"isom\0\0\0\0mp42qt  ")[..];
        let mp4 = &boxed(b"ftyp", b"isom\0\0\0\0isommp41")[..];
        let (header, fragment) = (&boxed(b"moov", &[0; 8])[..], &boxed(b"moof", &[0; 8])[..]);
        let data = &boxed(b"mdat", &[0; 8])[..];
        let other = &boxed(b"junk", &[0; 8])[..];
        for (name, boxes, must_stay) in [
            ("fragmented", vec![quicktime, header, fragment, data], true),
            ("data first", vec![quicktime, header, data, fragment], true),
            ("two brands", vec![also_quicktime, header, fragment], true),
            ("no brand", vec![header, fragment, data], true),
            ("cut", vec![quicktime, header, fragment, &data[..12]], true),
            ("mp4", vec![mp4, header, fragment, data], false),
            ("whole", vec![quicktime, header, data], false),
            ("moved", vec![quicktime, fragment, data, header], false),
            ("other box first", vec![other, header, fragment], true),
            ("late brand", vec![data, mp4, header, fragment], true),
        ] {
            let file = temp_file(&dir, &format!("{name}.mov"), &boxes.concat());
            assert_eq!(header_must_stay(&file), must_stay, "{name}");
            let fragmented = must_stay || name == "mp4";
            assert_eq!(is_fragmented(&file), fragmented, "{name}");
        }
        assert!(!header_must_stay(Path::new("C:/no/such/file.mov")));
    }
}
