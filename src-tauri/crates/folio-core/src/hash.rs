use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use xxhash_rust::xxh3::Xxh3;

const CHUNK_BYTES: u64 = 1024 * 1024; // 1 MiB head + 1 MiB tail

/// Computes a fast, strictly read-only content fingerprint:
/// XXH3-64 over (first 1 MB + last 1 MB + 8-byte little-endian file size).
/// For files <= 2 MB, hashes the entire file plus size in a single read.
pub fn fast_file_hash(path: &Path) -> io::Result<(String, u64)> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let mut hasher = Xxh3::new();

    if size <= CHUNK_BYTES * 2 {
        let mut buf = vec![0u8; size as usize];
        file.read_exact(&mut buf)?;
        hasher.update(&buf);
    } else {
        let mut head = vec![0u8; CHUNK_BYTES as usize];
        file.read_exact(&mut head)?;
        hasher.update(&head);

        file.seek(SeekFrom::End(-(CHUNK_BYTES as i64)))?;
        let mut tail = vec![0u8; CHUNK_BYTES as usize];
        file.read_exact(&mut tail)?;
        hasher.update(&tail);
    }

    hasher.update(&size.to_le_bytes());
    let digest = hasher.digest();
    Ok((format!("{:016x}_{}", digest, size), size))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn fast_hash_small_and_large_files_read_only() {
        let dir = std::env::temp_dir().join(format!("folio_hash_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        let small = dir.join("small.bin");
        std::fs::write(&small, b"hello folio photo library").unwrap();
        let (h1, s1) = fast_file_hash(&small).unwrap();
        let (h2, s2) = fast_file_hash(&small).unwrap();
        assert_eq!(h1, h2);
        assert_eq!(s1, s2);
        assert_eq!(s1, 25);

        // Create a 3 MB file and verify changing first byte or last byte changes hash
        let large = dir.join("large.bin");
        {
            let mut f = File::create(&large).unwrap();
            let block = vec![0xABu8; 1024 * 1024];
            f.write_all(&block).unwrap();
            f.write_all(&block).unwrap();
            f.write_all(&block).unwrap();
        }
        let (hl1, sl1) = fast_file_hash(&large).unwrap();
        assert_eq!(sl1, 3 * 1024 * 1024);

        // Mutate last byte
        let large2 = dir.join("large2.bin");
        {
            let mut f = File::create(&large2).unwrap();
            let block = vec![0xABu8; 1024 * 1024];
            f.write_all(&block).unwrap();
            f.write_all(&block).unwrap();
            let mut last = vec![0xABu8; 1024 * 1024];
            last[1024 * 1024 - 1] = 0xCD;
            f.write_all(&last).unwrap();
        }
        let (hl2, _) = fast_file_hash(&large2).unwrap();
        assert_ne!(hl1, hl2);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
