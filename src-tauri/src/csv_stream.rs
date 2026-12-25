//! 只写入原生对话框选中的新文件。取消、过期或失败时释放临时文件。
use std::{
    collections::HashMap,
    io::Write,
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::State;
use tempfile::NamedTempFile;
use uuid::Uuid;
struct Output {
    file: NamedTempFile,
    path: PathBuf,
    last: Instant,
}
#[derive(Default)]
pub struct Exports(Mutex<HashMap<Uuid, Output>>);
impl Exports {
    pub fn expire(&self) {
        self.0
            .lock()
            .unwrap()
            .retain(|_, f| f.last.elapsed() < Duration::from_secs(300));
    }
    fn write(&self, id: Uuid, action: &str, text: &str) -> Result<String, String> {
        let mut all = self.0.lock().unwrap();
        let mut out = all.remove(&id).ok_or("导出已取消或过期")?;
        match action {
            "append" if text.len() <= 32 * 1024 * 1024 => {
                out.file
                    .write_all(text.as_bytes())
                    .map_err(|_| "文件写入失败，请检查剩余空间")?;
                out.last = Instant::now();
                all.insert(id, out);
            }
            "finish" => {
                out.file.as_file().sync_all().map_err(|_| "同步文件失败")?;
                out.file
                    .persist_noclobber(out.path)
                    .map_err(|_| "文件保存失败，请选择新文件名")?;
            }
            "cancel" => {}
            _ => return Err("数据块过大或操作无效".into()),
        }
        Ok(id.to_string())
    }
}
#[tauri::command]
pub async fn csv_stream(
    exports: State<'_, Exports>,
    action: String,
    id: String,
    text: String,
) -> Result<String, String> {
    if action != "begin" {
        return exports.write(
            Uuid::parse_str(&id).map_err(|_| "无效导出")?,
            &action,
            &text,
        );
    }
    let Some(dest) = rfd::AsyncFileDialog::new()
        .add_filter("CSV", &["csv"])
        .set_file_name("opshub.csv")
        .save_file()
        .await
    else {
        return Ok(String::new());
    };
    let path = dest.path().to_owned();
    if path.exists()
        || !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("csv"))
    {
        return Err("请选择未占用的 .csv 文件名".into());
    }
    let file = NamedTempFile::new_in(path.parent().ok_or("目标路径无效")?)
        .map_err(|_| "无法创建临时文件")?;
    let id = Uuid::new_v4();
    let mut all = exports.0.lock().unwrap();
    if all.len() >= 4 {
        return Err("已有 4 个导出任务".into());
    }
    all.insert(
        id,
        Output {
            file,
            path,
            last: Instant::now(),
        },
    );
    Ok(id.to_string())
}
#[test]
fn streaming_csv() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("data.csv");
    let exports = Exports::default();
    for action in ["cancel", "finish", "finish"] {
        let id = Uuid::new_v4();
        exports.0.lock().unwrap().insert(
            id,
            Output {
                path: path.clone(),
                last: Instant::now(),
                file: NamedTempFile::new_in(dir.path()).unwrap(),
            },
        );
        for _ in 0..21 {
            exports
                .write(id, "append", &"hello\r\n".repeat(500))
                .unwrap();
        }
        let existed = path.exists();
        assert_eq!(exports.write(id, action, "").is_err(), existed);
        assert_eq!(path.exists(), action == "finish");
    }
    assert_eq!(
        std::fs::read_to_string(path).unwrap().lines().count(),
        10500
    );
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}
