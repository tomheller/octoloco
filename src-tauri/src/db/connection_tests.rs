//! D4, K2: connection settings of the Db opener.

use super::*;

struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("octoloco-conn-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn settings(c: &Connection) -> (String, i64, i64) {
    let mode: String = c
        .pragma_query_value(None, "journal_mode", |r| r.get(0))
        .unwrap();
    let fk: i64 = c
        .pragma_query_value(None, "foreign_keys", |r| r.get(0))
        .unwrap();
    let busy: i64 = c
        .pragma_query_value(None, "busy_timeout", |r| r.get(0))
        .unwrap();
    (mode, fk, busy)
}

#[test]
fn writer_and_readers_use_wal_foreign_keys_and_busy_timeout() {
    let dir = TempDir::new("pragmas");
    let db = Db::open_in_dir(&dir.0).unwrap();
    let (mode, fk, busy) = db.write(|c| Ok(settings(c))).unwrap();
    assert_eq!(mode.to_ascii_lowercase(), "wal");
    assert_eq!(fk, 1);
    assert!(busy > 0, "busy_timeout {busy}");
    let (mode, fk, busy) = db.read(|c| Ok(settings(c))).unwrap();
    assert_eq!(mode.to_ascii_lowercase(), "wal");
    assert_eq!(fk, 1);
    assert!(busy > 0, "busy_timeout {busy}");
}

#[test]
fn database_file_is_placed_in_the_given_app_data_dir() {
    let dir = TempDir::new("place");
    let _db = Db::open_in_dir(&dir.0).unwrap();
    let file = dir.0.join(DB_FILE_NAME);
    assert!(file.is_file(), "{} missing", file.display());
    let entries: Vec<_> = std::fs::read_dir(&dir.0)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert!(
        entries.iter().all(|n| n.starts_with(DB_FILE_NAME)),
        "{entries:?}"
    );
}

#[test]
fn one_writer_and_a_small_read_pool() {
    let dir = TempDir::new("pool");
    let db = Db::open_in_dir(&dir.0).unwrap();
    // Exactly one writer: a single connection behind a mutex.
    let _: &Mutex<Connection> = &db.writer;
    assert_eq!(db.readers.max_size(), READ_POOL_SIZE);
    assert!((1..=8).contains(&READ_POOL_SIZE));
    // Readers can never write.
    let err = db.read(|c| Ok(c.execute("INSERT INTO me (id, login) VALUES (1, 'x')", [])?));
    assert!(err.is_err());
    db.write(|c| Ok(c.execute("INSERT INTO me (id, login) VALUES (1, 'x')", [])?))
        .unwrap();
}
