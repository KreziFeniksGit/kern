//! Minimal 3MF writer.
//!
//! Writes a 3MF core package: an OPC ZIP archive (stored entries, fixed
//! timestamps for deterministic bytes) holding `[Content_Types].xml`,
//! `_rels/.rels` and one `3D/3dmodel.model`. The model uses millimetres, one
//! mesh object and one build item, with the same counter-clockwise outward
//! triangles as the STL writers. No production extension, materials or
//! components are written, which is all a slicer needs for a single body.

use std::fmt::Write as _;

use crate::TriangleMesh;

const CONTENT_TYPES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\n\
 <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\n\
 <Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/>\n\
</Types>\n";

const RELATIONSHIPS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n\
 <Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/>\n\
</Relationships>\n";

/// Write the mesh as a 3MF package in model units of millimetres.
pub fn write_3mf(mesh: &TriangleMesh) -> Vec<u8> {
    let model = model_xml(mesh);
    let files: [(&str, &[u8]); 3] = [
        ("[Content_Types].xml", CONTENT_TYPES.as_bytes()),
        ("_rels/.rels", RELATIONSHIPS.as_bytes()),
        ("3D/3dmodel.model", model.as_bytes()),
    ];
    zip_stored(&files)
}

/// The 3MF core model part: one mesh object built once, coordinates in mm.
fn model_xml(mesh: &TriangleMesh) -> String {
    let vertices = mesh.vertices();
    let triangles = mesh.triangles();
    let mut out = String::with_capacity(256 + vertices.len() * 72 + triangles.len() * 52);
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str(
        "<model unit=\"millimeter\" xml:lang=\"en-US\" \
         xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\n",
    );
    out.push_str(" <resources>\n  <object id=\"1\" type=\"model\">\n   <mesh>\n    <vertices>\n");
    for p in vertices {
        let _ = writeln!(
            out,
            "     <vertex x=\"{}\" y=\"{}\" z=\"{}\"/>",
            p.x, p.y, p.z
        );
    }
    out.push_str("    </vertices>\n    <triangles>\n");
    for [a, b, c] in triangles {
        let _ = writeln!(out, "     <triangle v1=\"{a}\" v2=\"{b}\" v3=\"{c}\"/>");
    }
    out.push_str(
        "    </triangles>\n   </mesh>\n  </object>\n </resources>\n <build>\n  <item objectid=\"1\"/>\n </build>\n</model>\n",
    );
    out
}

/// CRC-32 (IEEE 802.3, reflected polynomial 0xEDB88320), as ZIP stores it.
fn crc32(data: &[u8]) -> u32 {
    let mut table = [0_u32; 256];
    for (index, slot) in table.iter_mut().enumerate() {
        let mut value = index as u32;
        for _ in 0..8 {
            value = if value & 1 != 0 {
                0xEDB8_8320 ^ (value >> 1)
            } else {
                value >> 1
            };
        }
        *slot = value;
    }
    let mut crc = !0_u32;
    for &byte in data {
        crc = table[((crc ^ u32::from(byte)) & 0xFF) as usize] ^ (crc >> 8);
    }
    !crc
}

/// A ZIP archive of stored (uncompressed) entries with fixed 1980-01-01
/// timestamps, so the same mesh always gives the same bytes.
fn zip_stored(files: &[(&str, &[u8])]) -> Vec<u8> {
    let capacity = files
        .iter()
        .map(|(name, data)| data.len() + 76 + 2 * name.len())
        .sum::<usize>()
        + 22;
    let mut out: Vec<u8> = Vec::with_capacity(capacity);
    let mut directory: Vec<(u32, &str, u32, u32)> = Vec::with_capacity(files.len());
    for &(name, data) in files {
        let offset = out.len() as u32;
        let crc = crc32(data);
        let size = data.len() as u32;
        let name_len = name.len() as u16;
        // Local file header.
        out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0x0021_u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        directory.push((offset, name, crc, size));
    }
    let central_offset = out.len() as u32;
    for &(offset, name, crc, size) in &directory {
        let name_len = name.len() as u16;
        // Central directory header.
        out.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0x0021_u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes()); // extra field length
        out.extend_from_slice(&0_u16.to_le_bytes()); // comment length
        out.extend_from_slice(&0_u16.to_le_bytes()); // disk number start
        out.extend_from_slice(&0_u16.to_le_bytes()); // internal attributes
        out.extend_from_slice(&0_u32.to_le_bytes()); // external attributes
        out.extend_from_slice(&offset.to_le_bytes()); // local header offset
        out.extend_from_slice(name.as_bytes());
    }
    let central_size = out.len() as u32 - central_offset;
    let count = files.len() as u16;
    // End of central directory.
    out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&central_size.to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zip_has_stored_entries_with_valid_crcs() {
        let files: [(&str, &[u8]); 2] = [("a.txt", b"hello"), ("dir/b.bin", &[0, 1, 2, 3, 255])];
        let archive = zip_stored(&files);
        assert_eq!(&archive[..4], &[0x50, 0x4B, 0x03, 0x04]);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let mut at = 0_usize;
        for &(name, data) in &files {
            assert_eq!(&archive[at..at + 4], &[0x50, 0x4B, 0x03, 0x04]);
            let u16_at = |offset: usize| {
                u16::from_le_bytes([archive[at + offset], archive[at + offset + 1]])
            };
            let u32_at = |offset: usize| {
                u32::from_le_bytes([
                    archive[at + offset],
                    archive[at + offset + 1],
                    archive[at + offset + 2],
                    archive[at + offset + 3],
                ])
            };
            assert_eq!(u16_at(8), 0, "stored method");
            assert_eq!(u32_at(14), crc32(data));
            assert_eq!(u32_at(18) as usize, data.len());
            assert_eq!(u32_at(22) as usize, data.len());
            let name_len = u16_at(26) as usize;
            let extra_len = u16_at(28) as usize;
            assert_eq!(&archive[at + 30..at + 30 + name_len], name.as_bytes());
            let start = at + 30 + name_len + extra_len;
            assert_eq!(&archive[start..start + data.len()], data);
            at = start + data.len();
        }
    }
}
