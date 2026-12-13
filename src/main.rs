fn orientation_exif_segment(orientation: u8) -> [u8; 36] {
    [
        0xFF,
        0xE1,
        0x00,
        0x22, // APP1 marker i dužina
        b'E',
        b'x',
        b'i',
        b'f',
        0,
        0,
        b'I',
        b'I',
        42,
        0, // TIFF zaglavlje, little-endian
        8,
        0,
        0,
        0, // Pozicija prve tabele tagova
        1,
        0, // Broj tagova
        0x12,
        0x01,
        3,
        0, // Orientation (0x0112), tip SHORT
        1,
        0,
        0,
        0, // Jedna vrednost
        orientation,
        0,
        0,
        0,
        0,
        0,
        0,
        0, // Kraj, nema sledeće tabele
    ]
}

fn next_segment_offset(marker_offset: usize, segment_length: u16) -> usize {
    marker_offset + 2 + usize::from(segment_length)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next();
    let output_path = args.next();

    match path {
        Some(image_path) => {
            println!("Image path: {image_path}");
            let result = std::fs::read(&image_path);

            match result {
                Ok(bytes) => {
                    println!("Read {} bytes", bytes.len());
                    if bytes.starts_with(&[0xFF, 0xD8]) {
                        println!("JPEG marker found");
                        let mut offset = 2;

                        let mut metadata_ranges = Vec::new();
                        let mut orientation_to_keep = None;

                        while let Some([0xFF, marker]) = bytes.get(offset..offset + 2) {
                            if *marker == 0xDA {
                                println!("Start of Scan at {offset}");
                                break;
                            }

                            if !matches!(*marker, 0xC0..=0xC2 | 0xC4 | 0xDB | 0xDD | 0xE0..=0xEF | 0xFE)
                            {
                                break;
                            }
                            let Some([high, low]) = bytes.get(offset + 2..offset + 4) else {
                                break;
                            };

                            let length = u16::from_be_bytes([*high, *low]);
                            println!("APP marker FF {:02X} at {offset}", *marker);
                            let next_offset = next_segment_offset(offset, length);
                            if length < 2 || next_offset > bytes.len() {
                                eprintln!("Invalid JPEG segment length at byte {offset}");
                                std::process::exit(1);
                            }

                            if *marker == 0xE1 {
                                if let Some(payload) = bytes.get(offset + 4..next_offset) {
                                    if payload.starts_with(b"Exif\0\0") {
                                        println!("EXIF segment range: {offset}..{next_offset}");
                                        let tiff_bytes = &payload[b"Exif\0\0".len()..];

                                        match exif::Reader::new().read_raw(tiff_bytes.to_vec()) {
                                            Ok(metadata) => {
                                                if let Some(field) = metadata.get_field(
                                                    exif::Tag::Orientation,
                                                    exif::In::PRIMARY,
                                                ) {
                                                    if let Some(orientation) =
                                                        field.value.get_uint(0)
                                                    {
                                                        println!("EXIF orientation: {orientation}");
                                                        if (2..=8).contains(&orientation)
                                                            && orientation_to_keep.is_none()
                                                        {
                                                            orientation_to_keep =
                                                                Some((offset, orientation as u8));
                                                        }
                                                    }
                                                }
                                            }
                                            Err(error) => eprintln!("Could not read EXIF: {error}"),
                                        }
                                        metadata_ranges.push(offset..next_offset);
                                    } else if payload.starts_with(b"http://ns.adobe.com/xap/1.0/\0")
                                    {
                                        println!("XMP segment range: {offset}..{next_offset}");
                                        metadata_ranges.push(offset..next_offset);
                                    }
                                }
                            }

                            offset = next_offset;
                        }
                        println!(
                            "Loop stopped at {offset}, next bytes: {:02X?}",
                            bytes.get(offset..offset + 2)
                        );
                        println!("Metadata ranges: {metadata_ranges:?}");
                        let Some(output_path) = output_path else {
                            return;
                        };
                        if bytes.get(offset..offset + 2) != Some(&[0xFF, 0xDA][..]) {
                            eprintln!(
                                "Could not scan JPEG headers up to Start of Scan; no output written"
                            );
                            std::process::exit(1);
                        }
                        let mut cleaned_bytes = Vec::new();
                        let mut copy_from = 0;

                        for range in &metadata_ranges {
                            cleaned_bytes.extend_from_slice(&bytes[copy_from..range.start]);
                            if let Some((exif_offset, orientation)) = orientation_to_keep {
                                if range.start == exif_offset {
                                    cleaned_bytes
                                        .extend_from_slice(&orientation_exif_segment(orientation));
                                }
                            }
                            copy_from = range.end;
                        }

                        cleaned_bytes.extend_from_slice(&bytes[copy_from..]);

                        println!("Cleaned size: {} bytes", cleaned_bytes.len());

                        let result = std::fs::OpenOptions::new()
                            .write(true)
                            .create_new(true)
                            .open(&output_path)
                            .and_then(|mut file| {
                                std::io::Write::write_all(&mut file, &cleaned_bytes)
                            });

                        match result {
                            Ok(()) => println!("Saved: {output_path}"),
                            Err(error) => eprintln!("Could not save {output_path}: {error}"),
                        }
                    } else {
                        eprintln!("Missing JPEG start marker");
                    }
                }
                Err(error) => {
                    eprintln!("Could not read the image: {error}");
                }
            }
        }
        None => {
            eprintln!("Usage: metadata-cleaner <image-path> [output-path]");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::orientation_exif_segment;

    #[test]
    fn generated_exif_preserves_orientation() {
        let segment = orientation_exif_segment(6);
        let metadata = exif::Reader::new()
            .read_raw(segment[10..].to_vec())
            .expect("generated TIFF data should be valid");

        let orientation = metadata
            .get_field(exif::Tag::Orientation, exif::In::PRIMARY)
            .and_then(|field| field.value.get_uint(0));

        assert_eq!(orientation, Some(6));
    }
    #[test]
    fn cli_removes_xmp_and_preserves_orientation() {
        use std::{fs, process::Command};

        let dir = std::env::temp_dir().join(format!("metadata-cleaner-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let input = dir.join("input.jpeg");
        let output = dir.join("output.jpeg");

        let mut expected = vec![0xFF, 0xD8];
        expected.extend_from_slice(&orientation_exif_segment(6));

        let xmp = b"http://ns.adobe.com/xap/1.0/\0<xmp/>";
        let mut original = expected.clone();
        original.extend_from_slice(&[0xFF, 0xE1]);
        original.extend_from_slice(&((xmp.len() + 2) as u16).to_be_bytes());
        original.extend_from_slice(xmp);

        let tail = [0xFF, 0xDA, 0, 0, 0xFF, 0xD9];
        original.extend_from_slice(&tail);
        expected.extend_from_slice(&tail);
        fs::write(&input, original).unwrap();

        let run = Command::new("cargo")
            .args(["run", "--quiet", "--"])
            .arg(&input)
            .arg(&output)
            .output()
            .unwrap();

        let actual = fs::read(&output);
        fs::remove_dir_all(&dir).unwrap();

        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert_eq!(actual.unwrap(), expected);
    }
}
