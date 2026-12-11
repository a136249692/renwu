use crate::{backup, db};
use rusqlite::Connection;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const APP_ID: &str = "com.taskmanager.app";

pub struct Store {
    pub conn: Connection,
    pub data_dir: PathBuf,
}

impl Store {
    pub fn open() -> Result<Self, String> {
        Self::open_at(default_data_dir())
    }

    pub fn open_at(data_dir: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(&data_dir).map_err(|e| format!("创建数据目录失败: {e}"))?;
        let conn = db::init_db(&data_dir.join("tasks.db"));
        conn.execute_batch("PRAGMA foreign_keys=ON")
            .map_err(|e| e.to_string())?;
        Ok(Self { conn, data_dir })
    }

    pub fn folders(&self) -> Result<Vec<db::Folder>, String> {
        db::list_folders(&self.conn)
    }
    pub fn tasks(&self, folder_id: i64) -> Result<Vec<db::Task>, String> {
        db::list_tasks(&self.conn, folder_id)
    }
    pub fn maps(&self) -> Result<Vec<db::Mindmap>, String> {
        db::list_mindmaps(&self.conn)
    }
    pub fn nodes(&self, map_id: i64) -> Result<Vec<db::MindmapNode>, String> {
        db::list_mindmap_nodes(&self.conn, map_id)
    }
    pub fn edges(&self, map_id: i64) -> Result<Vec<db::MindmapEdge>, String> {
        db::list_mindmap_edges(&self.conn, map_id)
    }
    pub fn image_folders(&self) -> Result<Vec<db::ImageFolder>, String> {
        db::list_image_folders(&self.conn)
    }
    pub fn image_items(&self, folder_id: i64) -> Result<Vec<db::ImageItem>, String> {
        db::list_image_items(&self.conn, folder_id)
    }

    pub fn update_task_content(&self, id: i64, old: &str, new: &str) -> Result<(), String> {
        db::update_task_content(&self.conn, id, new)?;
        if old != new {
            db::save_task_history(&self.conn, id, old, new, "edit")?;
        }
        Ok(())
    }

    pub fn delete_mindmap(&self, id: i64) -> Result<(), String> {
        let (nodes, files) = db::delete_mindmap(&self.conn, id)?;
        for rel in files {
            let _ = fs::remove_file(db::images_root(&self.data_dir).join(rel));
        }
        for node in nodes {
            let _ = fs::remove_dir_all(db::mindmap_image_dir(&self.data_dir, node));
        }
        Ok(())
    }

    pub fn delete_node(&self, id: i64) -> Result<(), String> {
        let files = db::delete_node_images(&self.conn, id)?;
        db::delete_mindmap_node(&self.conn, id)?;
        for rel in files {
            let _ = fs::remove_file(db::images_root(&self.data_dir).join(rel));
        }
        let _ = fs::remove_dir_all(db::mindmap_image_dir(&self.data_dir, id));
        Ok(())
    }

    pub fn delete_image_folder(&self, id: i64) -> Result<(), String> {
        db::delete_image_folder(&self.conn, id)?;
        let path = db::folder_image_dir(&self.data_dir, id);
        if path.exists() {
            fs::remove_dir_all(path).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn delete_image_item(&self, id: i64) -> Result<(), String> {
        let rel = self
            .conn
            .query_row("SELECT file_path FROM image_items WHERE id=?1", [id], |r| {
                r.get::<_, String>(0)
            })
            .map_err(|_| "图片不存在".to_string())?;
        db::delete_image_item(&self.conn, id)?;
        let _ = fs::remove_file(db::images_root(&self.data_dir).join(rel));
        Ok(())
    }

    pub fn backup(
        &self,
        dest: &Path,
        storage: HashMap<String, String>,
    ) -> Result<backup::BackupReport, String> {
        backup::create_backup(
            &self.conn,
            &self.data_dir,
            Some(&self.data_dir.join("config")),
            dest,
            storage,
        )
    }

    /// 恢复前关闭当前连接，避免 Windows 下占用 tasks.db；完成后立即重新打开，无需等待进程重启。
    pub fn restore(&mut self, src: &Path) -> Result<backup::RestoreReport, String> {
        let bytes = fs::read(src).map_err(|e| format!("读取备份失败: {e}"))?;
        let old = std::mem::replace(
            &mut self.conn,
            Connection::open_in_memory().map_err(|e| e.to_string())?,
        );
        drop(old);
        let result = backup::restore_from_zip(
            &bytes,
            &self.data_dir,
            Some(&self.data_dir.join("config")),
            &self.data_dir.join("tasks.db"),
        );
        self.conn = db::init_db(&self.data_dir.join("tasks.db"));
        self.conn
            .execute_batch("PRAGMA foreign_keys=ON")
            .map_err(|e| e.to_string())?;
        result
    }

    pub fn open_data_dir(&self) -> Result<(), String> {
        open::that(&self.data_dir).map_err(|e| e.to_string())
    }
}

pub fn default_data_dir() -> PathBuf {
    if let Some(path) = std::env::var_os("GLASS_CANVAS_DATA_DIR") {
        return PathBuf::from(path);
    }
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Library")
        .join("Application Support");
    #[cfg(all(unix, not(target_os = "macos")))]
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(APP_ID)
}

pub fn unique_image_name(original: &str) -> String {
    let ext = Path::new(original)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("png");
    format!("{}.{}", uuid::Uuid::new_v4(), ext.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn database_reuses_legacy_schema_and_cleans_files() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::open_at(tmp.path().to_path_buf()).unwrap();
        let folder = db::create_folder(&store.conn, "测试").unwrap();
        let task = db::create_task(&store.conn, folder.id, "任务", 20.0, 100.0).unwrap();
        assert_eq!(store.tasks(folder.id).unwrap()[0].content, "任务");
        store
            .update_task_content(task.id, "任务", "新内容")
            .unwrap();
        assert_eq!(
            db::list_task_history(&store.conn, task.id).unwrap().len(),
            1
        );
        let map = db::create_mindmap(&store.conn, "导图").unwrap();
        let node = db::create_mindmap_node(&store.conn, map.id, "节点", 0.0, 0.0).unwrap();
        let img =
            db::save_mindmap_node_image(&store.conn, &store.data_dir, node.id, "x.png", b"png")
                .unwrap();
        assert!(db::images_root(&store.data_dir)
            .join(&img.file_path)
            .exists());
        store.delete_mindmap(map.id).unwrap();
        assert!(!db::images_root(&store.data_dir)
            .join(&img.file_path)
            .exists());
    }

    #[test]
    fn task_stages_reordering_calendar_and_history_match_legacy() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::open_at(tmp.path().to_path_buf()).unwrap();
        let folder = db::create_folder(&store.conn, "工作").unwrap();
        let a = db::create_task(&store.conn, folder.id, "A", 20.0, 100.0).unwrap();
        let b =
            db::create_task_with_stage(&store.conn, folder.id, "B", 20.0, 40.0, "review").unwrap();
        assert_eq!(a.stage, "todo");
        assert_eq!(b.stage, "review");
        let done = db::set_stage(&store.conn, a.id, "done").unwrap();
        assert!(done.is_completed);
        let todo = db::toggle_task(&store.conn, a.id, false).unwrap();
        assert_eq!(todo.stage, "todo");
        db::update_task_position(&store.conn, a.id, 333.0, 444.0).unwrap();
        let mut conn = store.conn;
        db::reorder_tasks(&mut conn, vec![b.id, a.id]).unwrap();
        db::set_calendar_date(&conn, a.id, Some("2026-12-11")).unwrap();
        db::save_task_history(&conn, a.id, "A", "A2", "edit").unwrap();
        assert_eq!(db::list_calendar_tasks(&conn).unwrap().len(), 1);
        assert_eq!(db::list_task_history(&conn, a.id).unwrap().len(), 1);
        let a2 = db::list_tasks(&conn, folder.id)
            .unwrap()
            .into_iter()
            .find(|t| t.id == a.id)
            .unwrap();
        assert_eq!((a2.x, a2.y), (333.0, 444.0));
        db::delete_task(&conn, a.id).unwrap();
        assert_eq!(db::list_tasks(&conn, folder.id).unwrap().len(), 1);
    }

    #[test]
    fn mindmap_edges_and_view_constraints_match_legacy() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::open_at(tmp.path().to_path_buf()).unwrap();
        let map = db::create_mindmap(&store.conn, "设计").unwrap();
        let a = db::create_mindmap_node(&store.conn, map.id, "A", 0.0, 0.0).unwrap();
        let b = db::create_mindmap_node(&store.conn, map.id, "B", 200.0, 0.0).unwrap();
        assert!(db::add_mindmap_edge(&store.conn, map.id, a.id, a.id).is_err());
        let edge = db::add_mindmap_edge(&store.conn, map.id, a.id, b.id).unwrap();
        assert!(db::add_mindmap_edge(&store.conn, map.id, a.id, b.id).is_err());
        db::update_mindmap_view(&store.conn, map.id, 22.0, 33.0, 1.4).unwrap();
        db::update_mindmap_font_size(&store.conn, map.id, 18).unwrap();
        let map2 = db::list_mindmaps(&store.conn).unwrap().remove(0);
        assert_eq!(
            (map2.pan_x, map2.pan_y, map2.zoom, map2.font_size),
            (22.0, 33.0, 1.4, 18)
        );
        db::delete_mindmap_node(&store.conn, a.id).unwrap();
        assert!(db::list_mindmap_edges(&store.conn, map.id)
            .unwrap()
            .is_empty());
        assert!(db::list_mindmap_nodes(&store.conn, map.id)
            .unwrap()
            .iter()
            .all(|n| n.id != a.id));
        assert_eq!(edge.map_id, map.id);
    }

    #[test]
    fn image_files_roundtrip_and_delete_without_orphans() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::open_at(tmp.path().to_path_buf()).unwrap();
        let folder = db::create_image_folder(&store.conn, "素材").unwrap();
        let name = unique_image_name("屏幕截图.PNG");
        assert!(name.ends_with(".png"));
        let item = db::save_image(
            &store.conn,
            &store.data_dir,
            folder.id,
            &name,
            "说明",
            b"image-bytes",
        )
        .unwrap();
        assert_eq!(
            db::read_image_file(&store.data_dir, folder.id, &item.file_path).unwrap(),
            b"image-bytes"
        );
        db::update_image_item(&store.conn, item.id, 30.0, 50.0, 320.0, 180.0, "新说明", 7).unwrap();
        let item2 = db::list_image_items(&store.conn, folder.id)
            .unwrap()
            .remove(0);
        assert_eq!((item2.title.as_str(), item2.z), ("新说明", 7));
        let path = db::images_root(&store.data_dir).join(&item.file_path);
        store.delete_image_item(item.id).unwrap();
        assert!(!path.exists());
        let other =
            db::save_image(&store.conn, &store.data_dir, folder.id, "a.png", "", b"a").unwrap();
        let other_path = db::images_root(&store.data_dir).join(&other.file_path);
        store.delete_image_folder(folder.id).unwrap();
        assert!(!other_path.exists());
        assert!(store.image_folders().unwrap().is_empty());
    }

    #[test]
    fn restore_reopens_connection_without_process_restart() {
        let tmp = tempfile::tempdir().unwrap();
        let mut store = Store::open_at(tmp.path().join("data")).unwrap();
        let folder = db::create_folder(&store.conn, "备份夹").unwrap();
        let zip = tmp.path().join("a.zip");
        store.backup(&zip, HashMap::new()).unwrap();
        db::rename_folder(&store.conn, folder.id, "已改变").unwrap();
        store.restore(&zip).unwrap();
        assert_eq!(store.folders().unwrap()[0].name, "备份夹");
    }

    #[test]
    fn invalid_restore_preserves_the_active_database_connection() {
        let tmp = tempfile::tempdir().unwrap();
        let mut store = Store::open_at(tmp.path().join("data")).unwrap();
        let folder = db::create_folder(&store.conn, "原数据").unwrap();
        let invalid = tmp.path().join("invalid.zip");
        fs::write(&invalid, b"not a zip").unwrap();

        assert!(store.restore(&invalid).is_err());
        assert_eq!(store.folders().unwrap()[0].name, "原数据");
        db::create_task(&store.conn, folder.id, "恢复失败后仍可写入", 0.0, 0.0).unwrap();
        assert_eq!(store.tasks(folder.id).unwrap().len(), 1);
    }
}
