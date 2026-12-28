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
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

/// UUID of the top-level box holding XMP in ISO media files (XMP Specification, part 3).
const XMP_UUID: [u8; 16] = [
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

/// A fragmented file (OBS records them) whose movie header (`moov`) stands before the first
/// fragment (`moof`), by where its XMP goes. The header must stay there: behind the fragments,
/// other programs cannot open the video any more (#795). The toolkit moves it there when it grows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fragmented {
    /// Into the header: nothing can be written.
    QuickTime,
    /// Into a box of its own. The toolkit copies some of the XMP into the header all the same (a
    /// start timecode, a copyright), so frename writes that box itself ([`write_xmp_box`], #800).
    Other,
}

/// Whether the file is fragmented, with its header in front. One whose header is behind the
/// fragments already cannot get worse.
///
/// The answer is known at the first fragment, so the thousands after it are not read, and a file
/// cut short later counts too. The file's name does not matter.
pub(super) fn fragmented(path: &Path) -> Option<Fragmented> {
    let before_a_fragment = || -> io::Result<Option<Fragmented>> {
        let mut file = File::open(path)?;
        let len = file.metadata()?.len();
        // Without a brand in front, the toolkit takes the file for an old QuickTime movie.
        let (mut pos, mut header, mut kind) = (0, false, Fragmented::QuickTime);
        while let Some(b) = read_header(&mut file, pos, len)? {
            match &b.kind {
                b"ftyp" if pos == 0 && !has_quicktime_brand(&mut file, &b)? => {
                    kind = Fragmented::Other
                }
                b"moov" => header = true,
                b"moof" => return Ok(header.then_some(kind)),
                _ => {}
            }
            pos = b.end;
        }
        Ok(None)
    };
    before_a_fragment().unwrap_or(None)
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

/// Write `packet` as the XMP of an ISO media file: into its XMP box when it fits there, else into a
/// new box at the end of the file, and the old one becomes free space. No other box changes. The new
/// box is whole before the old one goes, so a crash in between leaves the old XMP or both; a reader
/// takes the last. An `InvalidData` error means that the boxes do not fill the file, so that nothing
/// can be added after them (a copy that did not finish); nothing is written then.
pub(super) fn write_xmp_box(path: &Path, packet: &[u8]) -> io::Result<()> {
    let mut file = File::options().read(true).write(true).open(path)?;
    let len = file.metadata()?.len();
    let (mut pos, mut old) = (0, None);
    while let Some(b) = read_header(&mut file, pos, len)? {
        // Size 0: the box goes to the end of the file, wherever that is.
        if read_bytes(&mut file, pos, 4)? == [0; 4] {
            return Err(invalid());
        }
        if &b.kind == b"uuid" && b.len() >= 16 && read_bytes(&mut file, b.payload, 16)? == XMP_UUID
        {
            old = Some((pos, b.payload + 16, b.end));
        }
        pos = b.end;
    }
    if pos != len {
        return Err(invalid());
    }
    let new_len = packet.len() as u64;
    if let Some((_, start, end)) = old.filter(|(_, start, end)| end - start >= new_len) {
        // Padded with spaces, as XMP packets are.
        let mut padded = packet.to_vec();
        padded.resize((end - start) as usize, b' ');
        file.seek(SeekFrom::Start(start))?;
        return file.write_all(&padded);
    }
    let size = u32::try_from(new_len + 24).map_err(|_| invalid())?;
    let new_box = [&size.to_be_bytes()[..], b"uuid", &XMP_UUID, packet].concat();
    file.seek(SeekFrom::Start(len))?;
    if let Err(e) = file.write_all(&new_box) {
        // A full disk: no half a box stays behind.
        let _ = file.set_len(len);
        return Err(e);
    }
    if let Some((start, _, _)) = old {
        file.seek(SeekFrom::Start(start + 4))?;
        file.write_all(b"free")?;
    }
    Ok(())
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

    /// #795: a header that stands before a fragment must stay there.
    #[test]
    fn a_file_with_its_header_before_a_fragment_is_fragmented() {
        let dir = crate::test_support::fresh_dir("bmff-fragmented");
        let quicktime = &boxed(b"ftyp", b"qt  \0\0\0\0qt  ")[..];
        let also_quicktime = &boxed(b"ftyp", b"isom\0\0\0\0mp42qt  ")[..];
        let mp4 = &boxed(b"ftyp", b"isom\0\0\0\0isommp41")[..];
        let (header, fragment) = (&boxed(b"moov", &[0; 8])[..], &boxed(b"moof", &[0; 8])[..]);
        let data = &boxed(b"mdat", &[0; 8])[..];
        let other = &boxed(b"junk", &[0; 8])[..];
        let in_header = Some(Fragmented::QuickTime);
        for (name, boxes, kind) in [
            (
                "fragmented",
                vec![quicktime, header, fragment, data],
                in_header,
            ),
            (
                "data first",
                vec![quicktime, header, data, fragment],
                in_header,
            ),
            (
                "two brands",
                vec![also_quicktime, header, fragment],
                in_header,
            ),
            ("no brand", vec![header, fragment, data], in_header),
            (
                "cut",
                vec![quicktime, header, fragment, &data[..12]],
                in_header,
            ),
            (
                "mp4",
                vec![mp4, header, fragment, data],
                Some(Fragmented::Other),
            ),
            ("whole", vec![quicktime, header, data], None),
            ("moved", vec![quicktime, fragment, data, header], None),
            ("other box first", vec![other, header, fragment], in_header),
            ("late brand", vec![data, mp4, header, fragment], in_header),
        ] {
            let file = temp_file(&dir, &format!("{name}.mov"), &boxes.concat());
            assert_eq!(fragmented(&file), kind, "{name}");
        }
        assert_eq!(fragmented(Path::new("C:/no/such/file.mov")), None);
    }

    /// #800: only the XMP box changes, and a file whose boxes do not fill it is left alone.
    #[test]
    fn an_xmp_box_is_added_filled_again_or_replaced() {
        let dir = crate::test_support::fresh_dir("bmff-write-xmp");
        let video = [boxed(b"ftyp", b"isom\0\0\0\0"), boxed(b"moov", &[0; 8])].concat();
        let file = temp_file(&dir, "clip.mp4", &video);
        let kinds = |file: &Path| -> Vec<[u8; 4]> {
            let mut open = File::open(file).expect("open");
            let len = open.metadata().expect("metadata").len();
            let (mut pos, mut kinds) = (0, Vec::new());
            while let Some(b) = read_header(&mut open, pos, len).expect("whole boxes") {
                kinds.push(b.kind);
                pos = b.end;
            }
            kinds
        };
        for (packet, expected) in [
            ("<a long packet/>", &[*b"ftyp", *b"moov", *b"uuid"][..]),
            ("<short/>", &[*b"ftyp", *b"moov", *b"uuid"]),
            (
                "<a much longer packet/>",
                &[*b"ftyp", *b"moov", *b"free", *b"uuid"],
            ),
        ] {
            write_xmp_box(&file, packet.as_bytes()).expect("written");
            assert_eq!(kinds(&file), expected, "{packet}");
            assert_eq!(find_xmp_packet(&file), Some(Some(packet.to_string())));
            assert!(std::fs::read(&file).expect("clip").starts_with(&video));
        }

        let to_the_end = [&video[..], &[0; 4], b"mdat", &[1; 9]].concat();
        let cut = [&video[..], &boxed(b"mdat", &[1; 9])[..12]].concat();
        for bytes in [to_the_end, cut] {
            let file = temp_file(&dir, "other.mp4", &bytes);
            let error = write_xmp_box(&file, b"<x/>").expect_err("refused");
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            assert_eq!(std::fs::read(&file).expect("clip"), bytes);
        }
    }
}
