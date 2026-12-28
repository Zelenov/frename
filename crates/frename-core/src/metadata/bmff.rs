//! Finding the XMP packet in a MOV/MP4 file by walking box headers.
//!
//! Adobe's XMP Toolkit reads XMP by parsing the whole movie header, sample tables included,
//! which took about 55 ms per clip: a folder scan of 1254 videos ran over a minute. The
//! packet itself sits in one known place, so this reads the box headers on the way there
//! and the packet, a handful of small reads. Writing goes through the toolkit, except into a
//! fragmented mp4 (see [`write_xmp_box`]).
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
    /// A QuickTime file: nothing can be written.
    XmpInHeader,
    /// An mp4. The toolkit copies some of the XMP into the header all the same (a
    /// start timecode, a copyright), so frename writes that box itself ([`write_xmp_box`], #800).
    XmpInOwnBox,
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
        let (mut pos, mut header, mut kind) = (0, false, Fragmented::XmpInHeader);
        while let Some(b) = read_header(&mut file, pos, len)? {
            match &b.kind {
                b"ftyp" if pos == 0 && !has_quicktime_brand(&mut file, &b)? => {
                    kind = Fragmented::XmpInOwnBox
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
                // The first one counts, as for the toolkit.
                if in_uuid.is_none() && read_bytes(&mut file, b.payload, 16)? == XMP_UUID {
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
/// new box at the end of the file. No other box changes, but further XMP boxes become free space.
///
/// Readers take the first XMP box (the toolkit does). A new one is whole before those in front of
/// it are freed, the first of them last, so a crash in between leaves the old XMP in effect and the
/// next save tidies up.
///
/// An `InvalidData` error means that a new box is needed and cannot be added: the boxes do not fill
/// the file (a copy that did not finish), or the last one has no size. Nothing is written then.
pub(super) fn write_xmp_box(path: &Path, packet: &[u8]) -> io::Result<()> {
    let mut file = open_alone(path)?;
    let len = file.metadata()?.len();
    let (mut pos, mut old) = (0, Vec::new());
    let mut can_append = false;
    while let Ok(Some(b)) = read_header(&mut file, pos, len) {
        // Size 0: the box goes to the end of the file, wherever that is.
        let has_size = read_bytes(&mut file, pos, 4)? != [0; 4];
        if &b.kind == b"uuid" && b.len() >= 16 && read_bytes(&mut file, b.payload, 16)? == XMP_UUID
        {
            old.push((pos + 4, b.payload + 16, b.end));
        }
        pos = b.end;
        can_append = has_size && pos == len;
    }
    let fits = |&(_, start, end): &(u64, u64, u64)| end - start >= packet.len() as u64;
    if let Some((_, start, end)) = old.first().copied().filter(fits) {
        write_at(&mut file, start, &padded(packet, (end - start) as usize))?;
        old.remove(0);
    } else if can_append {
        // Room for the XMP to grow, so that not every longer comment needs a new box.
        let content = padded(packet, packet.len() + packet.len() / 2 + 2048);
        let size = u32::try_from(content.len() + 24).map_err(|_| invalid())?;
        let new_box = [&size.to_be_bytes()[..], b"uuid", &XMP_UUID, &content].concat();
        if let Err(e) = write_at(&mut file, len, &new_box) {
            // A full disk: no half a box stays behind.
            let _ = file.set_len(len);
            return Err(e);
        }
    } else {
        return Err(invalid());
    }
    for (kind, _, _) in old.into_iter().rev() {
        write_at(&mut file, kind, b"free")?;
    }
    Ok(())
}

/// Open the file for writing, and on Windows only when no other program has it open, as the
/// toolkit does: a recorder may still be writing to its end.
fn open_alone(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.read(true).write(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0);
    options.open(path)
}

fn write_at(file: &mut File, pos: u64, bytes: &[u8]) -> io::Result<()> {
    file.seek(SeekFrom::Start(pos))?;
    file.write_all(bytes)
}

/// `packet` with spaces after it up to `len` bytes, as XMP packets are padded.
fn padded(packet: &[u8], len: usize) -> Vec<u8> {
    let mut padded = packet.to_vec();
    padded.resize(len, b' ');
    padded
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
        let in_header = Some(Fragmented::XmpInHeader);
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
                Some(Fragmented::XmpInOwnBox),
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

    /// The kinds of the boxes of `file`.
    fn kinds(file: &Path) -> Vec<[u8; 4]> {
        let mut open = File::open(file).expect("open");
        let len = open.metadata().expect("metadata").len();
        let (mut pos, mut kinds) = (0, Vec::new());
        while let Some(b) = read_header(&mut open, pos, len).expect("whole boxes") {
            kinds.push(b.kind);
            pos = b.end;
        }
        kinds
    }

    fn small_mp4() -> Vec<u8> {
        [boxed(b"ftyp", b"isom\0\0\0\0"), boxed(b"moov", &[0; 8])].concat()
    }

    /// #800: only the XMP box changes. A longer text fits into its padding, a much longer one needs
    /// a new box.
    #[test]
    fn an_xmp_box_is_added_filled_again_or_replaced() {
        let dir = crate::test_support::fresh_dir("bmff-write-xmp");
        let video = small_mp4();
        let file = temp_file(&dir, "clip.mp4", &video);
        let one_box = &[*b"ftyp", *b"moov", *b"uuid"][..];
        for (packet, expected) in [
            ("<short/>".to_string(), one_box),
            (format!("<{}/>", "a".repeat(1_500)), one_box),
            ("<short/>".to_string(), one_box),
            (
                format!("<{}/>", "b".repeat(5_000)),
                &[*b"ftyp", *b"moov", *b"free", *b"uuid"],
            ),
        ] {
            write_xmp_box(&file, packet.as_bytes()).expect("written");
            assert_eq!(kinds(&file), expected);
            assert_eq!(find_xmp_packet(&file), Some(Some(packet)));
            assert!(std::fs::read(&file).expect("clip").starts_with(&video));
        }
    }

    /// A crash between adding the new box and freeing the old one leaves two. The old one counts
    /// until the next save, which leaves one.
    #[test]
    fn the_first_of_two_xmp_boxes_counts_and_a_save_frees_the_other() {
        let dir = crate::test_support::fresh_dir("bmff-two-xmp");
        let xmp = |packet: &[u8]| boxed(b"uuid", &[&XMP_UUID[..], packet].concat());
        let two = [small_mp4(), xmp(b"<old/>"), xmp(b"<new/>")].concat();
        for (packet, expected) in [
            ("<x/>", [*b"ftyp", *b"moov", *b"uuid", *b"free"].to_vec()),
            (
                "<does not fit/>",
                [*b"ftyp", *b"moov", *b"free", *b"free", *b"uuid"].to_vec(),
            ),
        ] {
            let file = temp_file(&dir, "clip.mp4", &two);
            assert_eq!(find_xmp_packet(&file), Some(Some("<old/>".to_string())));

            write_xmp_box(&file, packet.as_bytes()).expect("written");

            assert_eq!(find_xmp_packet(&file), Some(Some(packet.to_string())));
            assert_eq!(kinds(&file), expected);
        }
    }

    /// Nothing is added behind a box without a size or one that is cut off.
    #[test]
    fn a_file_its_boxes_do_not_fill_gets_no_new_xmp_box() {
        let dir = crate::test_support::fresh_dir("bmff-no-room");
        let to_the_end = [&small_mp4()[..], &[0; 4], b"mdat", &[1; 9]].concat();
        let cut = [&small_mp4()[..], &boxed(b"mdat", &[1; 9])[..12]].concat();
        let few_bytes_more = [&small_mp4()[..], &[0; 3]].concat();
        for bytes in [to_the_end, cut, few_bytes_more] {
            let file = temp_file(&dir, "clip.mp4", &bytes);
            let error = write_xmp_box(&file, b"<x/>").expect_err("refused");
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            assert_eq!(std::fs::read(&file).expect("clip"), bytes);
        }
    }

    /// A recorder that still writes the file, even one that shares it, keeps it to itself.
    #[cfg(windows)]
    #[test]
    fn a_file_another_program_has_open_is_not_written() {
        let dir = crate::test_support::fresh_dir("bmff-held");
        let file = temp_file(&dir, "clip.mp4", &small_mp4());
        let recorder = File::options().write(true).open(&file).expect("recorder");

        assert!(write_xmp_box(&file, b"<x/>").is_err());

        drop(recorder);
        assert_eq!(std::fs::read(&file).expect("clip"), small_mp4());
    }
}
