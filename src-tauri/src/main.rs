#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod adapters;
mod backup;
mod bastion;
mod bin_store;
mod credentials;
mod csv_stream;
mod drivers;
mod edit;
mod model;
mod ops;
mod project_keys;
mod recycle;
mod redis_value;
mod repository;
mod scope;
mod service;
mod sql_session;
#[cfg(target_os = "macos")]
mod tab_menu;
mod transfer;
mod vault;
mod workspace;

use model::{Profile, JDBC};
use repository::Repository;
use serde_json::{json, Value};
use service::Service;
use tauri::{Manager, State};

#[tauri::command]
fn inventory(service: State<Service>) -> Result<Value, String> {
    let drivers: Vec<_> = JDBC
        .into_iter()
        .filter(|k| service.root.join("drivers").join(k).is_dir())
        .chain(["redis", "mongo"])
        .collect();
    Ok(
        json!({"unlocked":project_keys::unlocked()?,"profiles":service.db.list()?,"drivers":drivers,"ops":service.db.ops_inventory()?}),
    )
}
#[tauri::command]
async fn test_connection(
    project: Option<String>,
    id: Option<String>,
    profile: Profile,
    password: String,
    service: State<'_, Service>,
) -> Result<Value, String> {
    if let Some(p) = &project {
        project_keys::guard(p)?;
    }
    if let Some(t) = &profile.tunnel {
        t.check_project(project.as_deref().ok_or("请选择项目")?)?;
    }
    let password = match id {
        Some(id) => service.edit_secret(&id, &profile, &password)?,
        None => password,
    };
    service.run(&profile, &password, "test", "").await
}
#[tauri::command]
async fn update_connection(
    id: String,
    profile: Profile,
    password: String,
    remember: bool,
    service: State<'_, Service>,
) -> Result<(), String> {
    let target = uuid::Uuid::parse_str(&id).map_err(|_| "连接无效")?;
    let result = service
        .update_connection(&id, &profile, &password, remember)
        .await;
    audit("connection_update", target, result.is_ok());
    result
}
#[tauri::command]
async fn save_connection(
    project: String,
    profile: Profile,
    password: String,
    remember: bool,
    service: State<'_, Service>,
) -> Result<String, String> {
    service.db.require_project(&project)?;
    if let Some(t) = &profile.tunnel {
        t.check_project(&project)?;
    }
    service.run(&profile, &password, "test", "").await?;
    let _lease = service.drivers.access.read().await;
    if JDBC.contains(&profile.kind.as_str()) {
        service.resolve_driver(&profile)?;
    }
    let id =
        service
            .db
            .insert_project(&profile, remember.then_some(password.as_str()), &project)?;
    service
        .sessions
        .lock()
        .unwrap()
        .insert(id.clone(), password);
    Ok(id)
}
#[tauri::command]
async fn unlock(
    id: String,
    password: String,
    remember: bool,
    service: State<'_, Service>,
) -> Result<(), String> {
    let _guard = service
        .bin
        .lock
        .try_lock()
        .map_err(|_| "连接正忙，请稍后再试")?;
    let (profile, saved) = service.db.get(&id)?;
    service.run(&profile, &password, "test", "").await?;
    let _credentials = service.credentials.lock().unwrap();
    if remember || saved {
        service
            .db
            .update(&id, &profile, remember.then_some(password.as_str()))?;
    }
    service.sessions.lock().unwrap().insert(id, password);
    Ok(())
}
#[tauri::command]
fn disconnect(id: String, remove: bool, service: State<Service>) -> Result<(), String> {
    let _guard = service
        .bin
        .lock
        .try_lock()
        .map_err(|_| "回收操作中，请稍后重试")?;
    let mut plan = service
        .transfer
        .try_lock()
        .map_err(|_| "数据传输中，暂时无法断开连接")?;
    if plan.as_ref().is_some_and(|p| p.uses(&id)) {
        *plan = None;
    }
    let mut edit = service.bin.edit.lock().unwrap();
    if edit
        .as_ref()
        .is_some_and(|plan| crate::scope::root(&plan.id) == id)
    {
        *edit = None;
    }
    if remove && service.db.has_copies(&id)? {
        return Err("请先处理该连接的回收副本".into());
    }
    let _credentials = service.credentials.lock().unwrap();
    if remove {
        service.db.remove(&id)?;
    }
    service.sessions.lock().unwrap().remove(&id);
    Ok(())
}
#[tauri::command]
async fn execute(
    id: String,
    request_id: String,
    action: String,
    text: String,
    service: State<'_, Service>,
) -> Result<Value, String> {
    if uuid::Uuid::parse_str(&request_id).is_err()
        || !matches!(
            action.as_str(),
            "catalog"
                | "query"
                | "describe"
                | "script"
                | "browse"
                | "metadata"
                | "diagnostic"
                | "estimate"
                | "mongo_page"
                | "mongo_indexes"
        )
    {
        return Err("请求参数无效".into());
    }
    service.execute(&id, &request_id, &action, &text).await
}
#[tauri::command]
fn cancel(request_id: String, service: State<Service>) {
    if let Some(tx) = service.running.lock().unwrap().remove(&request_id) {
        let _ = tx.send(());
    }
}
#[tauri::command]
async fn export_csv(content: String, log: Option<bool>) -> Result<bool, String> {
    if content.len() > 12_000_000 {
        return Err("文件超出预览导出上限".into());
    }
    let log = log.unwrap_or(false);
    let ext = if log { "log" } else { "csv" };
    let Some(file) = rfd::AsyncFileDialog::new()
        .add_filter(ext, &[ext])
        .set_file_name(if log { "opshub.log" } else { "datahub.csv" })
        .save_file()
        .await
    else {
        return Ok(false);
    };
    if !file
        .path()
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case(ext))
    {
        return Err(format!("请使用 .{ext} 文件名"));
    }
    if log {
        use tokio::io::AsyncWriteExt;
        let mut out = tokio::fs::File::create_new(file.path())
            .await
            .map_err(|_| "请选择未占用的文件名")?;
        out.write_all(content.as_bytes())
            .await
            .map_err(|_| "无法写入日志")?;
        out.flush().await.map_err(|_| "无法保存日志")?;
        return Ok(true);
    }
    file.write(content.as_bytes())
        .await
        .map_err(|_| "无法写入文件")?;
    Ok(true)
}

#[tauri::command]
async fn guarded_delete(
    id: String,
    name: String,
    password: String,
    service: State<'_, Service>,
) -> Result<(), String> {
    let connection = uuid::Uuid::parse_str(&id).map_err(|_| "连接无效")?;
    let result = recycle::bounded(service.guarded_delete(&id, &name, &password)).await;
    audit("redis_delete", connection, result.is_ok());
    result
}
#[tauri::command]
async fn recycle_items(service: State<'_, Service>) -> Result<Vec<Value>, String> {
    service.list_copies()
}
#[tauri::command]
async fn resolve_copy(
    item: String,
    restore: bool,
    service: State<'_, Service>,
) -> Result<(), String> {
    let record = uuid::Uuid::parse_str(&item).map_err(|_| "回收记录无效")?;
    let result = recycle::bounded(service.recover(&item, restore)).await;
    audit(
        if restore { "restore" } else { "purge" },
        record,
        result.is_ok(),
    );
    result
}
fn audit(action: &str, target: uuid::Uuid, success: bool) {
    eprintln!(
        "[{}] time={} request={} actor=local action={action} target={target} success={success}",
        if success { "info" } else { "warn" },
        bin_store::now(),
        uuid::Uuid::new_v4()
    );
}
#[tauri::command]
async fn transfer_verify(item: String, service: State<'_, Service>) -> Result<Value, String> {
    tokio::time::timeout(std::time::Duration::from_secs(60), service.reconcile(&item))
        .await
        .map_err(|_| "对账超时，请手动核实")?
}
#[tauri::command]
async fn transfer_preview(
    request: transfer::Request,
    service: State<'_, Service>,
) -> Result<Value, String> {
    tokio::time::timeout(std::time::Duration::from_secs(55), service.preview(request))
        .await
        .map_err(|_| "预检超时，未写入数据")?
}
#[tauri::command]
async fn transfer_apply(
    token: String,
    password: String,
    service: State<'_, Service>,
) -> Result<Value, String> {
    let id = uuid::Uuid::parse_str(&token).map_err(|_| "无效的传输计划")?;
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(90),
        service.apply(&token, &password),
    )
    .await
    .unwrap_or_else(|_| Err("提交状态未知，请检查目标表，不要直接重试".into()));
    audit("transfer", id, result.is_ok());
    result
}
#[tauri::command]
async fn transfer_discard(token: String, service: State<'_, Service>) -> Result<(), String> {
    let mut plan = service.transfer.lock().await;
    if plan.as_ref().is_some_and(|p| p.token == token) {
        *plan = None;
    }
    Ok(())
}
#[tauri::command]
async fn edit_preview(
    id: String,
    change: edit::Change,
    service: State<'_, Service>,
) -> Result<Value, String> {
    tokio::time::timeout(
        std::time::Duration::from_secs(25),
        service.edit_preview(&id, change),
    )
    .await
    .map_err(|_| "预览超时，未写入数据库")?
}
#[tauri::command]
async fn edit_apply(
    token: String,
    password: String,
    service: State<'_, Service>,
) -> Result<(), String> {
    let request = uuid::Uuid::parse_str(&token).map_err(|_| "编辑令牌无效")?;
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(45),
        service.edit_apply(&token, &password),
    )
    .await
    .unwrap_or_else(|_| Err("状态未知，请核实原表和回收站，勿重复提交".into()));
    audit("table_edit", request, result.is_ok());
    result
}
#[tauri::command]
fn edit_discard(token: String, service: State<Service>) {
    let mut edit = service.bin.edit.lock().unwrap();
    if edit.as_ref().is_some_and(|p| p.token == token) {
        *edit = None;
    }
}
fn main() {
    let builder = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let builder = builder
        .menu(tab_menu::build)
        .on_menu_event(tab_menu::handle);
    builder
        .on_window_event(|window, event| {
            drivers::on_drop(window, event);
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if !workspace::can_leave() {
                    api.prevent_close()
                }
            }
        })
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            // 防止另一个进程在删除尚未提交时清除待核实副本。
            let lease = std::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(dir.join("workspace.lock"))?;
            lease
                .try_lock()
                .map_err(|_| std::io::Error::other("工作区已被使用，请先退出另一实例"))?;
            app.manage(lease);
            app.manage(backup::Jobs::default());
            app.manage(csv_stream::Exports::default());
            app.manage(sql_session::Pool::default());
            let _ = bastion::DIRECTORY.set(dir.clone());
            let db = Repository(dir.join("workspace.sqlite"));
            db.init()?;
            db.init_ops().map_err(std::io::Error::other)?;
            project_keys::init(&db).map_err(std::io::Error::other)?;
            app.manage(ops::Sessions::default());
            app.manage(ops::managed::Links::default());
            app.manage(ops::files::transfer::Jobs::default());
            app.manage(ops::engine::Pool::default());
            app.manage(ops::managed::Tested::default());
            db.init_bin().map_err(std::io::Error::other)?;
            app.manage(Service {
                links: app.state::<ops::managed::Links>().inner().clone(),
                pool: app.state::<ops::engine::Pool>().inner().clone(),
                transfer: Default::default(),
                credentials: Default::default(),
                drivers: Default::default(),
                bin: Default::default(),
                root: app.path().resource_dir()?.join("resources"),
                db,
                sessions: Default::default(),
                running: Default::default(),
            });
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                    handle.state::<csv_stream::Exports>().expire();
                    handle.state::<sql_session::Pool>().expire();
                    let state = handle.state::<Service>();
                    if let Ok(mut plan) = state.transfer.try_lock() {
                        if plan.as_ref().is_some_and(transfer::Plan::expired) {
                            *plan = None;
                        }
                    }
                    let _guard = state.bin.lock.lock().await;
                    {
                        let mut edit = state.bin.edit.lock().unwrap();
                        if edit.as_ref().is_some_and(edit::Plan::expired) {
                            *edit = None;
                        }
                    }
                    if state.db.expire(bin_store::now()).is_err() {
                        eprintln!(
                            "[error] request={} actor=local action=expire failed",
                            uuid::Uuid::new_v4()
                        )
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            bastion::bastion_sessions,
            ops::project_save,
            project_keys::project_access,
            project_keys::project_status,
            project_keys::project_lock,
            ops::project_link,
            ops::asset_save,
            ops::model_request,
            ops::containers::docker_request,
            ops::containers::docker_terminal,
            ops::managed::ssh_test,
            ops::files::ssh_files,
            ops::files::transfer::ssh_transfer,
            ops::files::transfer::ssh_transfer_control,
            ops::tools::ssh_monitor,
            ops::host::ssh_host,
            ops::tools::ssh_batch,
            ops::tools::ssh_book,
            ops::managed::ssh_connect,
            ops::managed::ssh_key_file,
            ops::managed::ssh_interact,
            ops::ssh::ssh_open,
            ops::ssh::ssh_input,
            ops::ssh::ssh_resize,
            ops::ssh::ssh_close,
            drivers::driver_list,
            drivers::driver_inspect,
            drivers::driver_import,
            drivers::driver_test,
            drivers::driver_default,
            drivers::driver_remove,
            edit_preview,
            edit_apply,
            edit_discard,
            transfer_verify,
            transfer_preview,
            transfer_apply,
            transfer_discard,
            redis_value::redis_detail,
            redis_value::redis_update,
            guarded_delete,
            recycle_items,
            resolve_copy,
            workspace::workspace_dirty,
            workspace::sql_file,
            workspace::query_archive,
            workspace::workspace_snapshot,
            export_csv,
            csv_stream::csv_stream,
            inventory,
            backup::database_backup,
            sql_session::sql_session,
            backup::cancel_database_backup,
            test_connection,
            save_connection,
            update_connection,
            unlock,
            disconnect,
            execute,
            cancel
        ])
        .build(tauri::generate_context!())
        .expect("OpsHub 启动失败")
        .run(|_, event| {
            if let tauri::RunEvent::ExitRequested { api, .. } = event {
                if !workspace::can_leave() {
                    api.prevent_exit()
                }
            }
        });
}

#[cfg(test)]
mod tests;
