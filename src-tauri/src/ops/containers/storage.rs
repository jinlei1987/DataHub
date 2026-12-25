use super::*;
use rfd::AsyncFileDialog;
use tokio::{
    fs::{self, File},
    io::{AsyncReadExt, AsyncWriteExt},
};
const IO: &str = "文件读写失败，请检查权限和空间";
const MAX: u64 = 16 * 1024 * 1024 * 1024;
const LIST: &str = r#"set -e
cd "$1"
for f in .[!.]* ..?* *; do
 if [ -L "$f" ];then k=link;elif [ -d "$f" ];then k=dir;elif [ -f "$f" ];then k=file;else continue;fi
 printf '%s\000%s\000' "$k" "$f"
done"#;
const READ: &str = r#"[ -f "$1" ] && [ ! -L "$1" ] || exit 73; cat "$1""#;
// 同一目录完整接收后再替换，覆盖前核对原版本并保留独立备份。上传不覆盖。
const PUT: &str = r#"set -eu
umask 077
p=$1
t=$(mktemp "$p.opshub.XXXXXX") || exit 74
trap 'rm -f "$t"' EXIT
if [ -n "$3" ];then
 [ -f "$p" ] && [ ! -L "$p" ] || exit 73
 h=$(sha256sum < "$p" | cut -d' ' -f1)
 [ "$h" = "$3" ] || exit 73
 cp -p "$p" "$t" || exit 74
fi
cat > "$t" || exit 74
[ "$(wc -c < "$t")" -eq "$2" ] || exit 74
if [ -n "$3" ];then
 b=$(mktemp "$p.bak.XXXXXX") || exit 74
 cp -p "$p" "$b" || exit 74
 for f in "$b" "$p";do
  h=$(sha256sum < "$f" | cut -d' ' -f1)
  [ "$h" = "$3" ] || exit 73
 done
 [ ! -L "$p" ] || exit 73
 mv "$t" "$p" || exit 74
 printf '%s' "$b"
else
 [ ! -e "$p" ] && [ ! -L "$p" ] || exit 73
 ln "$t" "$p" || exit 73
fi"#;
fn revision(bytes: &[u8]) -> String {
    format!("{:?}", ring::digest::digest(&ring::digest::SHA256, bytes))
        .trim_start_matches("SHA256:")
        .to_string()
}
fn path(p: &str) -> Result<&str> {
    if !p.starts_with('/')
        || p.len() > 1024
        || p.chars().any(char::is_control)
        || p.split('/').any(|c| matches!(c, "." | ".."))
    {
        return Err("请选择有效的容器绝对路径".into());
    }
    Ok(p)
}
fn editor(bytes: Vec<u8>) -> Result<Value> {
    if bytes.len() > 524288 || bytes.contains(&0) {
        return Err("编辑仅支持不超过 512 KiB 的 UTF-8 文本".into());
    }
    let rev = revision(&bytes);
    let text = String::from_utf8(bytes).map_err(|_| "文件不是 UTF-8 文本")?;
    Ok(json!({"text":text,"revision":rev}))
}
pub(super) async fn compose(action: &str, o: &Options) -> Result<Value> {
    let dialog = AsyncFileDialog::new().add_filter("Compose 配置", &["yaml", "yml"]);
    if action == "composeOpen" {
        let Some(file) = dialog.pick_file().await else {
            return Ok(json!({"cancelled":true}));
        };
        let mut data = vec![];
        File::open(file.path())
            .await
            .map_err(|_| IO)?
            .take(524289)
            .read_to_end(&mut data)
            .await
            .map_err(|_| IO)?;
        let mut v = editor(data)?;
        v["file"] = json!(file.file_name());
        return Ok(v);
    }
    let Some(file) = dialog.set_file_name("compose.yaml").save_file().await else {
        return Ok(json!({"cancelled":true}));
    };
    save_local(file.path(), o).await
}
async fn save_local(p: &std::path::Path, o: &Options) -> Result<Value> {
    if !matches!(p.extension().and_then(|x| x.to_str()), Some("yaml" | "yml")) {
        return Err("请选择 YAML 文件".into());
    }
    let mut backup = None;
    if let Ok(meta) = fs::symlink_metadata(p).await {
        if !meta.is_file()
            || meta.len() > 524288
            || o.revision.is_empty()
            || revision(&fs::read(p).await.map_err(|_| IO)?) != o.revision
        {
            return Err("只能覆盖已打开且版本未变的配置，或另存为新文件".into());
        }
        let b = p.with_extension(format!("yaml.{}.bak", uuid::Uuid::new_v4()));
        fs::copy(p, &b).await.map_err(|_| "备份失败，未写入")?;
        backup = Some(
            b.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string(),
        );
    }
    let tmp = p.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let mut file = File::create_new(&tmp).await.map_err(|_| IO)?;
    if backup.is_some() {
        file.set_permissions(fs::metadata(p).await.map_err(|_| IO)?.permissions())
            .await
            .map_err(|_| IO)?;
    }
    let saved = async {
        file.write_all(o.text.as_bytes()).await?;
        file.sync_all().await?;
        drop(file);
        if backup.is_some() {
            if revision(&fs::read(p).await?) != o.revision {
                return Err(std::io::Error::other("配置已变化"));
            }
            fs::rename(&tmp, p).await
        } else {
            fs::hard_link(&tmp, p).await
        }
    }
    .await;
    let _ = fs::remove_file(&tmp).await;
    saved.map_err(|_| IO)?;
    Ok(
        json!({"backup":backup,"revision":revision(o.text.as_bytes()),"file":p.file_name().unwrap_or_default().to_string_lossy()}),
    )
}
// 引擎标签不可直接作为文件访问权限。原生确认后重新匹配项目和单一配置路径。
async fn project(e: &Engine, action: &str, o: &Options) -> Result<Value> {
    use crate::ops::files;
    let p = std::path::Path::new(&o.path);
    if o.path.contains(',')
        || !matches!(p.extension().and_then(|v| v.to_str()), Some("yaml" | "yml"))
    {
        return Err("只支持单个 YAML 文件，多文件项目请单独打开配置".into());
    }
    let projects = resources::execute(e, "projects", o).await?;
    if !projects["rows"]
        .as_array()
        .is_some_and(|rows| rows.iter().any(|r| r[0] == o.name && r[2] == o.path))
    {
        return Err("项目配置路径已变化，请刷新".into());
    }
    let write = action == "projectWrite";
    match e {
        Engine::Local => {
            if !p.is_absolute()
                || !fs::symlink_metadata(p)
                    .await
                    .is_ok_and(|m| m.is_file() && m.len() <= 524288)
            {
                return Err("请选择本机 512 KiB 内的常规文件".into());
            }
            if write {
                return save_local(p, o).await;
            }
            editor(fs::read(p).await.map_err(|_| IO)?)
        }
        Engine::Managed(client) => {
            let remote = path(&o.path)?;
            let s = tokio::time::timeout(std::time::Duration::from_secs(20), files::open(client))
                .await
                .map_err(|_| "SFTP 连接超时")??;
            if !s
                .symlink_metadata(remote)
                .await
                .is_ok_and(|m| m.is_regular() && m.size.unwrap_or(u64::MAX) <= 524288)
            {
                return Err("远端文件不可用或超过 512 KiB".into());
            }
            if write {
                let mut v = files::save_text(&s, remote, &o.text, &o.revision).await?;
                v["revision"] = json!(format!(
                    "{:?}",
                    ring::digest::digest(&ring::digest::SHA256, o.text.as_bytes())
                ));
                return Ok(v);
            }
            let (text, revision) = files::read_text(&s, remote).await?;
            Ok(json!({"text":text,"revision":revision}))
        }
        Engine::Legacy(_) => Err("远程编辑需要受管 SSH 和 SFTP，请使用本机配置".into()),
    }
}
async fn transfer(e: &Engine, action: &str, id: &str, o: &Options) -> Result<Value> {
    let dialog = AsyncFileDialog::new();
    if matches!(action, "load" | "upload") {
        let Some(file) = dialog.pick_file().await else {
            return Ok(json!({"cancelled":true}));
        };
        let input = File::open(file.path()).await.map_err(|_| IO)?;
        let size = input.metadata().await.map_err(|_| IO)?.len();
        if size > MAX {
            return Err("文件超过 16 GiB".into());
        }
        if action == "load" {
            e.pipe(
                &["load", "--quiet"],
                input.take(size),
                tokio::io::sink(),
                2097152,
                1800,
            )
            .await?;
        } else {
            let dest = format!("{}/{}", o.path.trim_end_matches('/'), file.file_name());
            e.pipe(
                &[
                    "exec",
                    "-i",
                    id,
                    "sh",
                    "-c",
                    PUT,
                    "sh",
                    path(&dest)?,
                    &size.to_string(),
                    "",
                ],
                input.take(size),
                tokio::io::sink(),
                4096,
                1800,
            )
            .await?;
        }
    } else {
        let (args, file) = if action == "save" {
            (vec!["save", resources::image(&o.image)?], "image.tar")
        } else {
            (
                vec!["exec", id, "sh", "-c", READ, "sh", path(&o.path)?],
                o.path.rsplit('/').next().ok_or(IO)?,
            )
        };
        let Some(output) = dialog.set_file_name(file).save_file().await else {
            return Ok(json!({"cancelled":true}));
        };
        let f = File::create_new(output.path())
            .await
            .map_err(|_| "请选择未占用的文件名")?;
        if let Err(err) = e.pipe(&args, tokio::io::empty(), f, MAX, 1800).await {
            let _ = fs::remove_file(output.path()).await;
            return Err(err);
        }
    }
    Ok(json!({"ok":true}))
}
pub(super) async fn execute(e: &Engine, action: &str, id: &str, o: &Options) -> Result<Value> {
    if matches!(action, "projectRead" | "projectWrite") {
        return project(e, action, o).await;
    }
    if matches!(action, "composeOpen" | "composeSave") {
        return compose(action, o).await;
    }
    if matches!(action, "save" | "load" | "upload" | "download") {
        return transfer(e, action, id, o).await;
    }
    let p = path(&o.path)?;
    if action == "files" {
        let data = e.run(&["exec", id, "sh", "-c", LIST, "sh", p], &[]).await?;
        let raw = std::str::from_utf8(&data.out).map_err(|_| "目录含非 UTF-8 文件名")?;
        let parts = raw.split_terminator('\0').collect::<Vec<_>>();
        let mut rows = vec![];
        for pair in parts.as_chunks::<2>().0 {
            if !pair[1].chars().any(char::is_control) {
                rows.push([pair[0], pair[1]])
            }
        }
        rows.sort();
        return Ok(json!({"rows":rows}));
    }
    if action == "read" {
        return editor(
            e.run(&["exec", id, "sh", "-c", READ, "sh", p], &[])
                .await?
                .out,
        );
    }
    if o.revision.len() != 64 || !o.revision.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("请重新打开原文件".into());
    }
    let b = e
        .run(
            &[
                "exec",
                "-i",
                id,
                "sh",
                "-c",
                PUT,
                "sh",
                p,
                &o.text.len().to_string(),
                &o.revision,
            ],
            o.text.as_bytes(),
        )
        .await?;
    Ok(json!({"backup":String::from_utf8_lossy(&b.out),"revision":revision(o.text.as_bytes())}))
}
