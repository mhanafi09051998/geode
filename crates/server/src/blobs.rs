//! Content-addressed SHA-256 deduplicated blob store on local filesystem.
use anyhow::Result;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub fn blob_path(data_dir: &Path, sha256: &str) -> PathBuf {
    let clean: String = sha256.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    let a = clean.get(0..2).unwrap_or("00");
    let b = clean.get(2..4).unwrap_or("00");
    data_dir.join("blobs").join(a).join(b).join(&clean)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn store_bytes(data_dir: &Path, bytes: &[u8]) -> Result<(String, u64)> {
    let hash = sha256_hex(bytes);
    let dest = blob_path(data_dir, &hash);
    if !dest.exists() {
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = dest.with_extension(format!("tmp-{}", crate::state::new_id()));
        fs::write(&tmp, bytes)?;
        fs::rename(&tmp, &dest)?;
    }
    Ok((hash, bytes.len() as u64))
}

pub fn write_chunk(data_dir: &Path, upload_id: &str, index: u64, bytes: &[u8]) -> Result<()> {
    let clean_id: String = upload_id.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let dir = data_dir.join("uploads").join(&clean_id);
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{index:08}.part"));
    fs::write(path, bytes)?;
    Ok(())
}

pub fn assemble_chunks(data_dir: &Path, upload_id: &str) -> Result<(String, u64)> {
    let clean_id: String = upload_id.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let dir = data_dir.join("uploads").join(&clean_id);
    let mut parts: Vec<PathBuf> = fs::read_dir(&dir)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("part"))
        .collect();
    parts.sort();
    let tmp = data_dir.join("uploads").join(format!("{clean_id}.merged"));
    let mut out = File::create(&tmp)?;
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    let mut buf = [0u8; 64 * 1024];
    for p in &parts {
        let mut f = File::open(p)?;
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])?;
            hasher.update(&buf[..n]);
            total += n as u64;
        }
    }
    out.sync_all()?;
    drop(out);
    let hash: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    let dest = blob_path(data_dir, &hash);
    if !dest.exists() {
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(&tmp, &dest)?;
    } else {
        let _ = fs::remove_file(&tmp);
    }
    let _ = fs::remove_dir_all(&dir);
    Ok((hash, total))
}

pub fn read_range(data_dir: &Path, sha256: &str, start: u64, end_inclusive: u64) -> Result<Vec<u8>> {
    let path = blob_path(data_dir, sha256);
    let mut f = File::open(path)?;
    f.seek(SeekFrom::Start(start))?;
    let len = end_inclusive.saturating_sub(start).saturating_add(1) as usize;
    let mut buf = vec![0u8; len];
    let n = f.read(&mut buf)?;
    buf.truncate(n);
    Ok(buf)
}

pub fn read_all(data_dir: &Path, sha256: &str) -> Result<Vec<u8>> {
    Ok(fs::read(blob_path(data_dir, sha256))?)
}

pub fn gc_if_unreferenced(conn: &rusqlite::Connection, data_dir: &Path, sha256: &str) {
    let refs_nodes: i64 = conn
        .query_row("SELECT COUNT(*) FROM nodes WHERE sha256 = ?1", [sha256], |r| r.get(0))
        .unwrap_or(1);
    let refs_vers: i64 = conn
        .query_row("SELECT COUNT(*) FROM versions WHERE sha256 = ?1", [sha256], |r| r.get(0))
        .unwrap_or(1);
    if refs_nodes == 0 && refs_vers == 0 {
        let _ = fs::remove_file(blob_path(data_dir, sha256));
    }
}
