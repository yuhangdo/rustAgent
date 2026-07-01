use std::fs;
use std::io;
use std::path::Path;

pub fn atomic_write(path: &Path, content: &[u8]) -> io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    let temporary = parent.join(format!(
        ".{file_name}.{}.tmp",
        uuid::Uuid::new_v4().simple()
    ));
    fs::write(&temporary, content)?;
    match fs::rename(&temporary, path) {
        Ok(()) => Ok(()),
        Err(rename_error) => {
            // Windows cannot atomically replace every existing target. Preserve
            // compatibility there while still using a same-directory temp file.
            if path.exists() {
                let fallback = fs::write(path, content);
                let _ = fs::remove_file(&temporary);
                fallback
            } else {
                let _ = fs::remove_file(&temporary);
                Err(rename_error)
            }
        }
    }
}
