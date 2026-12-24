use std::sync::atomic::{AtomicBool, Ordering};
static PENDING: AtomicBool = AtomicBool::new(false);
#[tauri::command]
pub fn workspace_dirty(dirty: bool) {
    PENDING.store(dirty, Ordering::Release)
}
pub fn can_leave() -> bool {
    if !PENDING.load(Ordering::Acquire) {
        return true;
    }
    let confirmed = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Warning)
        .set_title("退出 DataHub？")
        .set_description(
            "当前存在未保存内容或正在运行的任务。退出将丢失草稿，已提交的数据库操作不会撤销。",
        )
        .set_buttons(rfd::MessageButtons::OkCancelCustom(
            "放弃并退出".into(),
            "返回工作区".into(),
        ))
        .show();
    let leave = matches!(confirmed,rfd::MessageDialogResult::Custom(ref s) if s=="放弃并退出")
        || confirmed == rfd::MessageDialogResult::Ok;
    if leave {
        PENDING.store(false, Ordering::Release)
    }
    leave
}
// SQL 仅由用户明确选择文件后读写，不接受 WebView 传入路径。
#[tauri::command]
pub async fn sql_file(content: Option<String>) -> Result<Option<String>, String> {
    let dialog = rfd::AsyncFileDialog::new().add_filter("SQL", &["sql"]);
    if let Some(text) = content {
        if text.len() > 65536 {
            return Err("SQL 文件超过 64 KiB".into());
        }
        let Some(f) = dialog.set_file_name("query.sql").save_file().await else {
            return Ok(None);
        };
        if !f
            .path()
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("sql"))
        {
            return Err("请选择 .sql 文件".into());
        }
        f.write(text.as_bytes())
            .await
            .map_err(|_| "无法写入 SQL 文件")?;
        return Ok(Some(f.file_name()));
    }
    let Some(f) = dialog.pick_file().await else {
        return Ok(None);
    };
    let meta = std::fs::metadata(f.path()).map_err(|_| "无法读取文件")?;
    if !meta.is_file()
        || meta.len() > 65536
        || !f
            .path()
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("sql"))
    {
        return Err("请选择 64 KiB 内的 .sql 文件".into());
    }
    let text = String::from_utf8(f.read().await).map_err(|_| "请选择 UTF-8 文本")?;
    Ok(Some(text.trim_start_matches('\u{feff}').to_owned()))
}

// 仅在用户主动选择文件后保存查询与历史。文件绑定本机钥匙串，和回收副本的用途分离。
#[tauri::command]
pub async fn query_archive(
    service: tauri::State<'_, crate::service::Service>,
    content: Option<String>,
) -> Result<Option<String>, String> {
    let dialog = rfd::AsyncFileDialog::new().add_filter("DataHub 加密查询", &["dhquery"]);
    let check = |path: &std::path::Path| -> Result<(), String> {
        if !path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("dhquery"))
        {
            return Err("请选择 .dhquery 文件".into());
        }
        Ok(())
    };
    let aad = "datahub-user-query-v1";
    if let Some(text) = content {
        if text.len() > 2_000_000 {
            return Err("查询存档超过 2 MB".into());
        }
        let Some(f) = dialog.set_file_name("工作区.dhquery").save_file().await else {
            return Ok(None);
        };
        check(f.path())?;
        let encrypted = {
            let _guard = service
                .bin
                .lock
                .try_lock()
                .map_err(|_| "请等待回收操作完成")?;
            service.bin.vault.seal(
                aad,
                &crate::vault::Snapshot {
                    name: text,
                    edit: None,
                    ttl: 0,
                    value: vec![],
                },
            )?
        };
        f.write(&encrypted).await.map_err(|_| "保存失败")?;
        return Ok(Some(String::new()));
    }
    let Some(f) = dialog.pick_file().await else {
        return Ok(None);
    };
    check(f.path())?;
    let meta = std::fs::metadata(f.path()).map_err(|_| "无法读取存档")?;
    if !meta.is_file() || meta.len() > 8_100_000 {
        return Err("存档无效".into());
    }
    let data = f.read().await;
    let _guard = service
        .bin
        .lock
        .try_lock()
        .map_err(|_| "请等待回收操作完成")?;
    Ok(Some(service.bin.vault.open(aad, data)?.name))
}
