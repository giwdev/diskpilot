use rusqlite::{Connection, params};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Satu baris indeks untuk satu file.
#[derive(Clone, Debug)]
pub struct FileRecord {
    pub size: u64,
    pub mtime_ns: i64,
    pub hash: Option<String>,
    pub pe_checked: bool,
    pub product_name: Option<String>,
    pub product_version: Option<String>,
}

/// Lokasi berkas indeks: folder `data` di samping exe (portable).
pub fn index_path() -> Option<PathBuf> {
    crate::util::data_dir().map(|d| d.join("index.sqlite3"))
}

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS files (
    path TEXT PRIMARY KEY,
    size INTEGER NOT NULL,
    mtime_ns INTEGER NOT NULL,
    hash TEXT,
    pe_checked INTEGER NOT NULL DEFAULT 0,
    product_name TEXT,
    product_version TEXT
);
CREATE TABLE IF NOT EXISTS visual (
    path TEXT PRIMARY KEY,
    size INTEGER NOT NULL,
    mtime_ns INTEGER NOT NULL,
    phash INTEGER,
    color INTEGER,
    width INTEGER NOT NULL DEFAULT 0,
    height INTEGER NOT NULL DEFAULT 0
)";

pub fn open_path(path: &Path) -> Option<Connection> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).ok()?;
    }
    let conn = Connection::open(path).ok()?;
    conn.execute_batch(SCHEMA).ok()?;
    // Indeks dari versi awal fitur foto mirip belum punya kolom warna.
    let _ = conn.execute("ALTER TABLE visual ADD COLUMN color INTEGER", []);
    Some(conn)
}

pub fn open() -> Option<Connection> {
    open_path(&index_path()?)
}

fn escape_like(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 4);
    for c in text.chars() {
        if c == '\\' || c == '%' || c == '_' {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Muat semua catatan indeks untuk file di bawah `root`.
pub fn load_scope(conn: &Connection, root: &str) -> Option<HashMap<String, FileRecord>> {
    let root = root.trim_end_matches('\\');
    let like = format!("{}%", escape_like(&format!("{}\\", root)));
    let mut stmt = conn
        .prepare(
            "SELECT path, size, mtime_ns, hash, pe_checked, product_name, product_version
             FROM files WHERE path = ?1 OR path LIKE ?2 ESCAPE '\\'",
        )
        .ok()?;
    let rows = stmt
        .query_map(params![root, like], |row| {
            Ok((
                row.get::<_, String>(0)?,
                FileRecord {
                    size: row.get::<_, i64>(1)? as u64,
                    mtime_ns: row.get(2)?,
                    hash: row.get(3)?,
                    pe_checked: row.get::<_, i64>(4)? != 0,
                    product_name: row.get(5)?,
                    product_version: row.get(6)?,
                },
            ))
        })
        .ok()?;
    let mut map = HashMap::new();
    for item in rows.flatten() {
        map.insert(item.0, item.1);
    }
    Some(map)
}

/// Simpan catatan yang baru/berubah, lalu hapus catatan file yang sudah tidak ada.
pub fn save(
    conn: &Connection,
    dirty: &HashMap<String, FileRecord>,
    stale: &[String],
) -> Option<()> {
    let tx = conn.unchecked_transaction().ok()?;
    {
        let mut upsert = tx
            .prepare(
                "INSERT INTO files (path, size, mtime_ns, hash, pe_checked, product_name, product_version)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(path) DO UPDATE SET
                   size = excluded.size,
                   mtime_ns = excluded.mtime_ns,
                   hash = excluded.hash,
                   pe_checked = excluded.pe_checked,
                   product_name = excluded.product_name,
                   product_version = excluded.product_version",
            )
            .ok()?;
        for (path, rec) in dirty {
            upsert
                .execute(params![
                    path,
                    rec.size as i64,
                    rec.mtime_ns,
                    rec.hash,
                    rec.pe_checked as i64,
                    rec.product_name,
                    rec.product_version
                ])
                .ok()?;
        }
        let mut del = tx.prepare("DELETE FROM files WHERE path = ?1").ok()?;
        for path in stale {
            del.execute(params![path]).ok()?;
        }
    }
    tx.commit().ok()?;
    Some(())
}

/// Hash persepsi satu gambar. `phash = None` berarti gambar tidak bisa dibaca
/// atau polos; tetap disimpan agar tidak dibuka ulang selama file tidak berubah.
#[derive(Clone, Debug, PartialEq)]
pub struct VisualRecord {
    pub size: u64,
    pub mtime_ns: i64,
    pub phash: Option<u64>,
    pub color: Option<u64>,
    pub width: u32,
    pub height: u32,
}

pub fn load_visual_scope(conn: &Connection, root: &str) -> Option<HashMap<String, VisualRecord>> {
    let root = root.trim_end_matches('\\');
    let like = format!("{}%", escape_like(&format!("{}\\", root)));
    let mut stmt = conn
        .prepare(
            "SELECT path, size, mtime_ns, phash, color, width, height
             FROM visual WHERE path = ?1 OR path LIKE ?2 ESCAPE '\\'",
        )
        .ok()?;
    let rows = stmt
        .query_map(params![root, like], |row| {
            Ok((
                row.get::<_, String>(0)?,
                VisualRecord {
                    size: row.get::<_, i64>(1)? as u64,
                    mtime_ns: row.get(2)?,
                    phash: row.get::<_, Option<i64>>(3)?.map(|v| v as u64),
                    color: row.get::<_, Option<i64>>(4)?.map(|v| v as u64),
                    width: row.get::<_, i64>(5)? as u32,
                    height: row.get::<_, i64>(6)? as u32,
                },
            ))
        })
        .ok()?;
    Some(rows.flatten().collect())
}

pub fn save_visual(
    conn: &Connection,
    dirty: &HashMap<String, VisualRecord>,
    stale: &[String],
) -> Option<()> {
    let tx = conn.unchecked_transaction().ok()?;
    {
        let mut upsert = tx
            .prepare(
                "INSERT INTO visual (path, size, mtime_ns, phash, color, width, height)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(path) DO UPDATE SET
                   size = excluded.size, mtime_ns = excluded.mtime_ns,
                   phash = excluded.phash, color = excluded.color, width = excluded.width, height = excluded.height",
            )
            .ok()?;
        for (path, r) in dirty {
            upsert
                .execute(params![
                    path,
                    r.size as i64,
                    r.mtime_ns,
                    r.phash.map(|v| v as i64),
                    r.color.map(|v| v as i64),
                    r.width as i64,
                    r.height as i64
                ])
                .ok()?;
        }
        let mut del = tx.prepare("DELETE FROM visual WHERE path = ?1").ok()?;
        for path in stale {
            del.execute(params![path]).ok()?;
        }
    }
    tx.commit().ok()?;
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_loads_and_deletes() {
        let dir = std::env::temp_dir().join(format!("diskpilot_idx_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let conn = open_path(&dir.join("index.sqlite3")).expect("open index");

        let rec = FileRecord {
            size: 10,
            mtime_ns: 123,
            hash: Some("abc".to_string()),
            pe_checked: true,
            product_name: Some("App".to_string()),
            product_version: Some("1.0".to_string()),
        };
        let mut dirty = HashMap::new();
        dirty.insert(r"C:\Data\a.txt".to_string(), rec.clone());
        dirty.insert(
            r"C:\Data\b.txt".to_string(),
            FileRecord {
                hash: None,
                ..rec.clone()
            },
        );
        dirty.insert(r"C:\Other\c.txt".to_string(), rec.clone());
        save(&conn, &dirty, &[]).expect("save");

        let scoped = load_scope(&conn, r"C:\Data").expect("load");
        assert_eq!(scoped.len(), 2);
        assert_eq!(scoped[r"C:\Data\a.txt"].hash.as_deref(), Some("abc"));
        assert_eq!(scoped[r"C:\Data\b.txt"].hash, None);

        let mut updated = HashMap::new();
        updated.insert(r"C:\Data\a.txt".to_string(), FileRecord { size: 20, ..rec });
        save(&conn, &updated, &[r"C:\Data\b.txt".to_string()]).expect("update");

        let scoped = load_scope(&conn, r"C:\Data").expect("load 2");
        assert_eq!(scoped.len(), 1);
        assert_eq!(scoped[r"C:\Data\a.txt"].size, 20);
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saves_visual_hashes() {
        let dir = std::env::temp_dir().join(format!("diskpilot_vidx_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let conn = open_path(&dir.join("index.sqlite3")).expect("open index");
        let mut dirty = HashMap::new();
        let rec = VisualRecord {
            size: 10,
            mtime_ns: 5,
            phash: Some(u64::MAX),
            color: Some(7),
            width: 4,
            height: 3,
        };
        dirty.insert("C:\\foto\\a.jpg".to_string(), rec.clone());
        save_visual(&conn, &dirty, &[]).unwrap();
        let loaded = load_visual_scope(&conn, "C:\\foto").unwrap();
        assert_eq!(loaded.get("C:\\foto\\a.jpg"), Some(&rec));
        save_visual(&conn, &HashMap::new(), &["C:\\foto\\a.jpg".to_string()]).unwrap();
        assert!(load_visual_scope(&conn, "C:\\foto").unwrap().is_empty());
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
