# Metadata Cleaner

A Rust command-line tool that inspects JPEG files and saves a separate copy with selected metadata removed. It removes recognized EXIF and standard XMP segments before the first Start of Scan marker and preserves EXIF orientation when needed, without recompressing the image.

## Usage

Inspect a JPEG:

```sh
cargo run -- photo.jpg
```

Save a cleaned copy:

```sh
cargo run -- photo.jpg cleaned-photo.jpeg
```

The output path must be new. The program keeps the original file intact.

## Orientation check

I tested the tool on a photo with `Orientation: 6`. Removing the entire EXIF segment made the first cleaned copy appear sideways. The current version writes a minimal EXIF segment with the original orientation value. ExifTool confirmed that Orientation was the only EXIF or XMP tag in the resulting test copy.

```sh
cargo test
```
