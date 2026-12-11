use rusqlite::Connection;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub struct AppState {
    pub conn: Mutex<Connection>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Folder {
    pub id: i64,
    pub name: String,
    pub created_at: i64,
    pub total: i64,
    pub completed: i64,
}

#[derive(Serialize, Clone, Debug)]
pub struct Task {
    pub id: i64,
    pub folder_id: i64,
    pub content: String,
    pub is_completed: bool,
    pub stage: String,
    pub created_at: i64,
    pub sort_order: i64,
    pub x: f64,
    pub y: f64,
    pub calendar_date: Option<String>,
}

/// 任务阶段：'todo'（待完成）/ 'review'（待确认）/ 'done'（已完成）
pub const STAGE_TODO: &str = "todo";
pub const STAGE_REVIEW: &str = "review";
pub const STAGE_DONE: &str = "done";

/// 把 stage 字符串规范到三态之一；未知值回退到 'todo'。
fn normalize_stage(s: Option<&str>) -> &'static str {
    match s {
        Some("review") => STAGE_REVIEW,
        Some("done") => STAGE_DONE,
        _ => STAGE_TODO,
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct TaskHistory {
    pub id: i64,
    pub task_id: i64,
    pub old_content: String,
    pub new_content: String,
    pub change_type: String,
    pub changed_at: i64,
}

/// 思维导图：一个导图（左侧可命名/切换，直接在 SQLite 建表）
#[derive(Serialize, Clone, Debug)]
pub struct Mindmap {
    pub id: i64,
    pub name: String,
    pub created_at: i64,
    pub pan_x: f64,
    pub pan_y: f64,
    pub zoom: f64,
    /// 整个导图统一的节点字号（px）。所有节点共用，切换导图各自记忆。
    pub font_size: i64,
}

/// 思维导图内的节点（内容块）
#[derive(Serialize, Clone, Debug)]
pub struct MindmapNode {
    pub id: i64,
    pub map_id: i64,
    pub content: String,
    pub x: f64,
    pub y: f64,
    pub created_at: i64,
}

/// 思维导图内的连线（节点间关系）
#[derive(Serialize, Clone, Debug)]
pub struct MindmapEdge {
    pub id: i64,
    pub map_id: i64,
    pub from_id: i64,
    pub to_id: i64,
}

/// 思维节点里的一张图片。file_path 存相对 images/ 根的路径
/// （形如 mindmap/<node_id>/<uuid>.png），便于整目录迁移。
#[derive(Serialize, Clone, Debug)]
pub struct MindmapNodeImage {
    pub id: i64,
    pub node_id: i64,
    pub file_name: String,
    pub file_path: String,
    pub created_at: i64,
}

/// 图片夹：一个独立的图片墙画布（左侧可命名/切换，图片文件按夹归档到本地）
#[derive(Serialize, Clone, Debug)]
pub struct ImageFolder {
    pub id: i64,
    pub name: String,
    pub created_at: i64,
    pub total: i64,
    pub pan_x: f64,
    pub pan_y: f64,
    pub zoom: f64,
}

/// 图片墙中的一张图片。file_path 存的是相对 images/ 根目录的路径
/// （形如 <folder_id>/<uuid>.png），便于整个目录迁移；读取时再拼接绝对路径。
#[derive(Serialize, Clone, Debug)]
pub struct ImageItem {
    pub id: i64,
    pub folder_id: i64,
    pub file_name: String,
    pub file_path: String,
    pub title: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub created_at: i64,
    /// 画布叠放层级（置顶），0 = 未设置（按插入顺序）
    pub z: i64,
}

pub fn init_db(db_path: &std::path::Path) -> Connection {
    std::fs::create_dir_all(db_path.parent().unwrap_or(std::path::Path::new(".")))
        .expect("Failed to create data dir");
    let conn = Connection::open(db_path).expect("Failed to open database");
    conn.pragma_update(None, "journal_mode", "WAL").ok();
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS folders (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            sort_order INTEGER DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS tasks (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            folder_id INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
            content TEXT NOT NULL,
            is_completed INTEGER NOT NULL DEFAULT 0,
            stage TEXT NOT NULL DEFAULT 'todo',
            created_at INTEGER NOT NULL,
            sort_order INTEGER DEFAULT 0,
            updated_at INTEGER,
            calendar_date TEXT
        );
        CREATE TABLE IF NOT EXISTS task_history (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            task_id INTEGER NOT NULL,
            old_content TEXT NOT NULL,
            new_content TEXT NOT NULL,
            change_type TEXT NOT NULL,
            changed_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_tasks_folder ON tasks(folder_id, is_completed, sort_order);
        CREATE TABLE IF NOT EXISTS mindmaps (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            pan_x REAL DEFAULT 40,
            pan_y REAL DEFAULT 40,
            zoom REAL DEFAULT 1.0,
            font_size INTEGER DEFAULT 13
        );
        CREATE TABLE IF NOT EXISTS mindmap_nodes (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            map_id INTEGER NOT NULL REFERENCES mindmaps(id) ON DELETE CASCADE,
            content TEXT NOT NULL,
            x REAL DEFAULT 0,
            y REAL DEFAULT 0,
            created_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS mindmap_edges (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            map_id INTEGER NOT NULL REFERENCES mindmaps(id) ON DELETE CASCADE,
            from_id INTEGER NOT NULL,
            to_id INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS mindmap_node_images (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            node_id INTEGER NOT NULL REFERENCES mindmap_nodes(id) ON DELETE CASCADE,
            file_name TEXT NOT NULL,
            file_path TEXT NOT NULL,
            created_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_mm_nodes_map ON mindmap_nodes(map_id);
        CREATE INDEX IF NOT EXISTS idx_mm_node_images_node ON mindmap_node_images(node_id);
        CREATE TABLE IF NOT EXISTS image_folders (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            pan_x REAL DEFAULT 40,
            pan_y REAL DEFAULT 40,
            zoom REAL DEFAULT 1.0
        );
        CREATE TABLE IF NOT EXISTS image_items (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            folder_id INTEGER NOT NULL REFERENCES image_folders(id) ON DELETE CASCADE,
            file_name TEXT NOT NULL,
            file_path TEXT NOT NULL,
            title TEXT DEFAULT '',
            x REAL DEFAULT 0,
            y REAL DEFAULT 0,
            width REAL DEFAULT 0,
            height REAL DEFAULT 0,
            created_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_image_items_folder ON image_items(folder_id);",
    )
    .expect("Failed to init schema");
    migrate(&conn);
    conn
}

/// Add x/y coordinate columns for the free-canvas layout (idempotent).
fn migrate(conn: &Connection) {
    let has_pos = conn
        .prepare("SELECT x FROM tasks LIMIT 0")
        .map(|_| true)
        .unwrap_or(false);
    if !has_pos {
        conn.execute_batch(
            "ALTER TABLE tasks ADD COLUMN x REAL DEFAULT 0;
             ALTER TABLE tasks ADD COLUMN y REAL DEFAULT 0;",
        )
        .expect("Failed to migrate tasks (x/y)");
    }
    let has_cal = conn
        .prepare("SELECT calendar_date FROM tasks LIMIT 0")
        .map(|_| true)
        .unwrap_or(false);
    if !has_cal {
        conn.execute_batch("ALTER TABLE tasks ADD COLUMN calendar_date TEXT;")
            .expect("Failed to migrate tasks (calendar_date)");
    }
    // stage 三态列：'todo' / 'review' / 'done'。旧数据默认 'todo'。
    let has_stage = conn
        .prepare("SELECT stage FROM tasks LIMIT 0")
        .map(|_| true)
        .unwrap_or(false);
    if !has_stage {
        conn.execute_batch("ALTER TABLE tasks ADD COLUMN stage TEXT NOT NULL DEFAULT 'todo';")
            .expect("Failed to migrate tasks (stage)");
        // 旧数据里 is_completed=1 的任务回退成 'done'，保持既有语义一致
        conn.execute(
            "UPDATE tasks SET stage = 'done' WHERE is_completed = 1 AND stage = 'todo'",
            [],
        )
        .ok();
    }
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS task_history (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            task_id INTEGER NOT NULL,
            old_content TEXT NOT NULL,
            new_content TEXT NOT NULL,
            change_type TEXT NOT NULL,
            changed_at INTEGER NOT NULL
        );",
    )
    .expect("Failed to create task_history");
    // mindmaps.font_size：整个导图统一的节点字号（px），旧库补列，默认 13。
    let has_font = conn
        .prepare("SELECT font_size FROM mindmaps LIMIT 0")
        .map(|_| true)
        .unwrap_or(false);
    if !has_font {
        conn.execute_batch("ALTER TABLE mindmaps ADD COLUMN font_size INTEGER DEFAULT 13;")
            .expect("Failed to migrate mindmaps (font_size)");
    }
    // image_items.z：卡片在画布上的叠放层级（置顶），旧库补列，默认 0。
    // 之前 z 只存在前端内存里，重启后置顶顺序全部丢失。
    let has_z = conn
        .prepare("SELECT z FROM image_items LIMIT 0")
        .map(|_| true)
        .unwrap_or(false);
    if !has_z {
        conn.execute_batch("ALTER TABLE image_items ADD COLUMN z INTEGER NOT NULL DEFAULT 0;")
            .expect("Failed to migrate image_items (z)");
    }
}

// ---------- Folders ----------

pub fn list_folders(conn: &Connection) -> Result<Vec<Folder>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT f.id, f.name, f.created_at,
                    (SELECT COUNT(*) FROM tasks t WHERE t.folder_id = f.id) AS total,
                    (SELECT COUNT(*) FROM tasks t WHERE t.folder_id = f.id AND t.stage IN ('done','review')) AS completed
             FROM folders f ORDER BY f.created_at ASC, f.id ASC",
        )
        .map_err(|e| e.to_string())?;
    let folders = stmt
        .query_map([], |row| {
            Ok(Folder {
                id: row.get(0)?,
                name: row.get(1)?,
                created_at: row.get(2)?,
                total: row.get(3)?,
                completed: row.get(4)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(folders)
}

pub fn create_folder(conn: &Connection, name: &str) -> Result<Folder, String> {
    let name = if name.trim().is_empty() {
        "未命名任务夹".to_string()
    } else {
        name.trim().to_string()
    };
    let now = now_millis();
    conn.execute(
        "INSERT INTO folders (name, created_at) VALUES (?1, ?2)",
        rusqlite::params![name, now],
    )
    .map_err(|e| e.to_string())?;
    let id = conn.last_insert_rowid();
    Ok(Folder {
        id,
        name,
        created_at: now,
        total: 0,
        completed: 0,
    })
}

pub fn rename_folder(conn: &Connection, id: i64, name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("名称不能为空".into());
    }
    conn.execute(
        "UPDATE folders SET name = ?1 WHERE id = ?2",
        rusqlite::params![name, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn delete_folder(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute("DELETE FROM folders WHERE id = ?1", rusqlite::params![id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

// ---------- Tasks ----------

pub fn list_tasks(conn: &Connection, folder_id: i64) -> Result<Vec<Task>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, folder_id, content, is_completed, stage, created_at, sort_order, x, y, calendar_date
             FROM tasks WHERE folder_id = ?1
             ORDER BY is_completed ASC, sort_order ASC, created_at ASC, id ASC",
        )
        .map_err(|e| e.to_string())?;
    let tasks = stmt
        .query_map([folder_id], |row| {
            let stage = normalize_stage(Some(&row.get::<_, String>(4)?)).to_string();
            let is_completed = row.get::<_, i64>(3)? != 0 || stage == "done";
            Ok(Task {
                id: row.get(0)?,
                folder_id: row.get(1)?,
                content: row.get(2)?,
                is_completed,
                stage,
                created_at: row.get(5)?,
                sort_order: row.get(6)?,
                x: row.get(7)?,
                y: row.get(8)?,
                calendar_date: row.get(9)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(tasks)
}

fn next_sort_order(conn: &Connection, folder_id: i64, is_completed: bool) -> Result<i64, String> {
    // 保持向后兼容：按 stage 分组，'done' 与 'todo'/'review' 分开排序。
    // 旧的 is_completed=true 视为 'done'；false 视为 'todo' 或 'review'（合并排序序列）。
    let stage_filter = if is_completed { "done" } else { "todo" };
    next_sort_order_for_stage(conn, folder_id, stage_filter)
}

/// 按 stage 分组计算下一个 sort_order（'todo' / 'review' / 'done' 独立序列）
fn next_sort_order_for_stage(
    conn: &Connection,
    folder_id: i64,
    stage: &str,
) -> Result<i64, String> {
    let v: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(sort_order), 0) + 1 FROM tasks WHERE folder_id = ?1 AND stage = ?2",
            rusqlite::params![folder_id, stage],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    Ok(v)
}

pub fn create_task(
    conn: &Connection,
    folder_id: i64,
    content: &str,
    x: f64,
    y: f64,
) -> Result<Task, String> {
    let content = if content.trim().is_empty() {
        "未命名任务".to_string()
    } else {
        content.trim().to_string()
    };
    let now = now_millis();
    let sort_order = next_sort_order(conn, folder_id, false)?;
    conn.execute(
        "INSERT INTO tasks (folder_id, content, is_completed, stage, created_at, sort_order, updated_at, x, y)
         VALUES (?1, ?2, 0, 'todo', ?3, ?4, ?3, ?5, ?6)",
        rusqlite::params![folder_id, content, now, sort_order, x, y],
    )
    .map_err(|e| e.to_string())?;
    let id = conn.last_insert_rowid();
    Ok(Task {
        id,
        folder_id,
        content,
        is_completed: false,
        stage: STAGE_TODO.to_string(),
        created_at: now,
        sort_order,
        x,
        y,
        calendar_date: None,
    })
}

/// 新建任务时可指定初始阶段（用于跨夹迁移保留 stage）。
pub fn create_task_with_stage(
    conn: &Connection,
    folder_id: i64,
    content: &str,
    x: f64,
    y: f64,
    stage: &str,
) -> Result<Task, String> {
    let content = if content.trim().is_empty() {
        "未命名任务".to_string()
    } else {
        content.trim().to_string()
    };
    let stage = normalize_stage(Some(stage)).to_string();
    let is_completed = stage == STAGE_DONE;
    let now = now_millis();
    let sort_order = next_sort_order_for_stage(conn, folder_id, &stage)?;
    conn.execute(
        "INSERT INTO tasks (folder_id, content, is_completed, stage, created_at, sort_order, updated_at, x, y)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?5, ?7, ?8)",
        rusqlite::params![folder_id, content, is_completed as i64, stage, now, sort_order, x, y],
    )
    .map_err(|e| e.to_string())?;
    let id = conn.last_insert_rowid();
    Ok(Task {
        id,
        folder_id,
        content,
        is_completed,
        stage,
        created_at: now,
        sort_order,
        x,
        y,
        calendar_date: None,
    })
}

pub fn update_task_content(conn: &Connection, id: i64, content: &str) -> Result<(), String> {
    let content = content.trim();
    conn.execute(
        "UPDATE tasks SET content = ?1, updated_at = ?2 WHERE id = ?3",
        rusqlite::params![content, now_millis(), id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn toggle_task(conn: &Connection, id: i64, is_completed: bool) -> Result<Task, String> {
    let folder_id: i64 = conn
        .query_row(
            "SELECT folder_id FROM tasks WHERE id = ?1",
            rusqlite::params![id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    // is_completed 与 stage 的桥接：true → 'done'，false → 'todo'。
    // 保留旧调用方（例如浏览器预览兜底）的二元语义。
    let stage = if is_completed { "done" } else { "todo" };
    let sort_order = next_sort_order(conn, folder_id, is_completed)?;
    conn.execute(
        "UPDATE tasks SET is_completed = ?1, stage = ?2, sort_order = ?3, updated_at = ?4 WHERE id = ?5",
        rusqlite::params![is_completed as i64, stage, sort_order, now_millis(), id],
    )
    .map_err(|e| e.to_string())?;
    read_task(conn, id)
}

/// 把任务设置到指定阶段：'todo' / 'review' / 'done'。
/// is_completed 与 stage 同步：只有 'done' 时 is_completed=1。
/// sort_order 在同 stage 内重新分配（每阶段各自独立排序序列）。
pub fn set_stage(conn: &Connection, id: i64, stage: &str) -> Result<Task, String> {
    let stage = normalize_stage(Some(stage)).to_string();
    let folder_id: i64 = conn
        .query_row(
            "SELECT folder_id FROM tasks WHERE id = ?1",
            rusqlite::params![id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    let is_completed = stage == STAGE_DONE;
    let sort_order = next_sort_order_for_stage(conn, folder_id, &stage)?;
    conn.execute(
        "UPDATE tasks SET is_completed = ?1, stage = ?2, sort_order = ?3, updated_at = ?4 WHERE id = ?5",
        rusqlite::params![is_completed as i64, stage, sort_order, now_millis(), id],
    )
    .map_err(|e| e.to_string())?;
    read_task(conn, id)
}

/// 读取单个任务（供 set_stage / toggle_task 复用）
fn read_task(conn: &Connection, id: i64) -> Result<Task, String> {
    let row: (i64, i64, String, i64, String, i64, i64, f64, f64, Option<String>) = conn
        .query_row(
            "SELECT id, folder_id, content, is_completed, stage, created_at, sort_order, x, y, calendar_date
             FROM tasks WHERE id = ?1",
            rusqlite::params![id],
            |r| Ok((
                r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?,
                r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?,
            )),
        )
        .map_err(|e| e.to_string())?;
    Ok(Task {
        id: row.0,
        folder_id: row.1,
        content: row.2,
        is_completed: row.3 != 0,
        stage: normalize_stage(Some(&row.4)).to_string(),
        created_at: row.5,
        sort_order: row.6,
        x: row.7,
        y: row.8,
        calendar_date: row.9,
    })
}

pub fn update_task_position(conn: &Connection, id: i64, x: f64, y: f64) -> Result<(), String> {
    conn.execute(
        "UPDATE tasks SET x = ?1, y = ?2, updated_at = ?3 WHERE id = ?4",
        rusqlite::params![x, y, now_millis(), id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Reorder tasks within one completion group given an ordered list of ids.
pub fn reorder_tasks(conn: &mut Connection, ids: Vec<i64>) -> Result<(), String> {
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    for (idx, id) in ids.iter().enumerate() {
        tx.execute(
            "UPDATE tasks SET sort_order = ?1, updated_at = ?2 WHERE id = ?3",
            rusqlite::params![(idx as i64) + 1, now_millis(), id],
        )
        .map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(())
}

pub fn delete_task(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute("DELETE FROM tasks WHERE id = ?1", rusqlite::params![id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// 获取所有设置了 calendar_date 的任务
pub fn list_calendar_tasks(conn: &Connection) -> Result<Vec<Task>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, folder_id, content, is_completed, stage, created_at, sort_order, x, y, calendar_date
             FROM tasks WHERE calendar_date IS NOT NULL
             ORDER BY calendar_date ASC, created_at ASC, id ASC",
        )
        .map_err(|e| e.to_string())?;
    let tasks = stmt
        .query_map([], |row| {
            let stage = normalize_stage(Some(&row.get::<_, String>(4)?)).to_string();
            let is_completed = row.get::<_, i64>(3)? != 0 || stage == STAGE_DONE;
            Ok(Task {
                id: row.get(0)?,
                folder_id: row.get(1)?,
                content: row.get(2)?,
                is_completed,
                stage,
                created_at: row.get(5)?,
                sort_order: row.get(6)?,
                x: row.get(7)?,
                y: row.get(8)?,
                calendar_date: row.get(9)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(tasks)
}

/// 设置任务的日历日期
pub fn set_calendar_date(conn: &Connection, id: i64, date_str: Option<&str>) -> Result<(), String> {
    conn.execute(
        "UPDATE tasks SET calendar_date = ?1, updated_at = ?2 WHERE id = ?3",
        rusqlite::params![date_str, now_millis(), id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 保存任务变更历史
pub fn save_task_history(
    conn: &Connection,
    task_id: i64,
    old_content: &str,
    new_content: &str,
    change_type: &str,
) -> Result<(), String> {
    conn.execute(
        "INSERT INTO task_history (task_id, old_content, new_content, change_type, changed_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![task_id, old_content, new_content, change_type, now_millis()],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 获取任务的变更历史
pub fn list_task_history(conn: &Connection, task_id: i64) -> Result<Vec<TaskHistory>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, task_id, old_content, new_content, change_type, changed_at
             FROM task_history WHERE task_id = ?1
             ORDER BY changed_at DESC",
        )
        .map_err(|e| e.to_string())?;
    let history = stmt
        .query_map([task_id], |row| {
            Ok(TaskHistory {
                id: row.get(0)?,
                task_id: row.get(1)?,
                old_content: row.get(2)?,
                new_content: row.get(3)?,
                change_type: row.get(4)?,
                changed_at: row.get(5)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(history)
}

// ---------- 思维导图 ----------

pub fn list_mindmaps(conn: &Connection) -> Result<Vec<Mindmap>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, name, created_at, pan_x, pan_y, zoom,
                    COALESCE(font_size, 13)
             FROM mindmaps ORDER BY created_at ASC, id ASC",
        )
        .map_err(|e| e.to_string())?;
    let maps = stmt
        .query_map([], |row| {
            Ok(Mindmap {
                id: row.get(0)?,
                name: row.get(1)?,
                created_at: row.get(2)?,
                pan_x: row.get(3)?,
                pan_y: row.get(4)?,
                zoom: row.get(5)?,
                font_size: row.get(6)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(maps)
}

pub fn create_mindmap(conn: &Connection, name: &str) -> Result<Mindmap, String> {
    let name = if name.trim().is_empty() {
        "未命名思维导图".to_string()
    } else {
        name.trim().to_string()
    };
    let now = now_millis();
    conn.execute(
        "INSERT INTO mindmaps (name, created_at) VALUES (?1, ?2)",
        rusqlite::params![name, now],
    )
    .map_err(|e| e.to_string())?;
    let id = conn.last_insert_rowid();
    Ok(Mindmap {
        id,
        name,
        created_at: now,
        pan_x: 40.0,
        pan_y: 40.0,
        zoom: 1.0,
        font_size: 13,
    })
}

pub fn rename_mindmap(conn: &Connection, id: i64, name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("名称不能为空".into());
    }
    conn.execute(
        "UPDATE mindmaps SET name = ?1 WHERE id = ?2",
        rusqlite::params![name, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn update_mindmap_view(
    conn: &Connection,
    id: i64,
    pan_x: f64,
    pan_y: f64,
    zoom: f64,
) -> Result<(), String> {
    conn.execute(
        "UPDATE mindmaps SET pan_x = ?1, pan_y = ?2, zoom = ?3 WHERE id = ?4",
        rusqlite::params![pan_x, pan_y, zoom, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 设置整个导图的统一节点字号（px）。取值范围由命令层/前端钳制，这里只负责落库。
pub fn update_mindmap_font_size(conn: &Connection, id: i64, font_size: i64) -> Result<(), String> {
    conn.execute(
        "UPDATE mindmaps SET font_size = ?1 WHERE id = ?2",
        rusqlite::params![font_size, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 删除导图。返回 (节点 id 列表, 节点图片相对路径列表)，
/// 供命令层清理 images/mindmap/<node_id>/ 下的物理文件与目录。
pub fn delete_mindmap(conn: &Connection, id: i64) -> Result<(Vec<i64>, Vec<String>), String> {
    // 收集该导图下所有节点 id 与图片相对路径
    let node_ids = {
        let mut stmt = conn
            .prepare("SELECT id FROM mindmap_nodes WHERE map_id = ?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([id], |r| r.get::<_, i64>(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        rows
    };
    let rels = {
        let mut stmt = conn
            .prepare(
                "SELECT i.file_path FROM mindmap_node_images i
                 JOIN mindmap_nodes n ON n.id = i.node_id WHERE n.map_id = ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([id], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        rows
    };
    // 先清理该导图的连线、节点图片与节点，避免遗留孤儿数据
    conn.execute(
        "DELETE FROM mindmap_node_images WHERE node_id IN (SELECT id FROM mindmap_nodes WHERE map_id = ?1)",
        rusqlite::params![id],
    )
    .map_err(|e| e.to_string())?;
    conn.execute(
        "DELETE FROM mindmap_edges WHERE map_id = ?1",
        rusqlite::params![id],
    )
    .map_err(|e| e.to_string())?;
    conn.execute(
        "DELETE FROM mindmap_nodes WHERE map_id = ?1",
        rusqlite::params![id],
    )
    .map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM mindmaps WHERE id = ?1", rusqlite::params![id])
        .map_err(|e| e.to_string())?;
    Ok((node_ids, rels))
}

// ---------- 思维导图节点 ----------

pub fn list_mindmap_nodes(conn: &Connection, map_id: i64) -> Result<Vec<MindmapNode>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, map_id, content, x, y, created_at
             FROM mindmap_nodes WHERE map_id = ?1 ORDER BY created_at ASC, id ASC",
        )
        .map_err(|e| e.to_string())?;
    let nodes = stmt
        .query_map([map_id], |row| {
            Ok(MindmapNode {
                id: row.get(0)?,
                map_id: row.get(1)?,
                content: row.get(2)?,
                x: row.get(3)?,
                y: row.get(4)?,
                created_at: row.get(5)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(nodes)
}

pub fn create_mindmap_node(
    conn: &Connection,
    map_id: i64,
    content: &str,
    x: f64,
    y: f64,
) -> Result<MindmapNode, String> {
    let content = content.to_string();
    let now = now_millis();
    conn.execute(
        "INSERT INTO mindmap_nodes (map_id, content, x, y, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![map_id, content, x, y, now],
    )
    .map_err(|e| e.to_string())?;
    let id = conn.last_insert_rowid();
    Ok(MindmapNode {
        id,
        map_id,
        content,
        x,
        y,
        created_at: now,
    })
}

pub fn update_mindmap_node_content(
    conn: &Connection,
    id: i64,
    content: &str,
) -> Result<(), String> {
    conn.execute(
        "UPDATE mindmap_nodes SET content = ?1 WHERE id = ?2",
        rusqlite::params![content, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn update_mindmap_node_position(
    conn: &Connection,
    id: i64,
    x: f64,
    y: f64,
) -> Result<(), String> {
    conn.execute(
        "UPDATE mindmap_nodes SET x = ?1, y = ?2 WHERE id = ?3",
        rusqlite::params![x, y, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn delete_mindmap_node(conn: &Connection, id: i64) -> Result<(), String> {
    // 同时删掉与该节点关联的连线
    conn.execute(
        "DELETE FROM mindmap_edges WHERE from_id = ?1 OR to_id = ?1",
        rusqlite::params![id],
    )
    .map_err(|e| e.to_string())?;
    conn.execute(
        "DELETE FROM mindmap_nodes WHERE id = ?1",
        rusqlite::params![id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

// ---------- 思维导图连线 ----------

pub fn list_mindmap_edges(conn: &Connection, map_id: i64) -> Result<Vec<MindmapEdge>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, map_id, from_id, to_id
             FROM mindmap_edges WHERE map_id = ?1 ORDER BY id ASC",
        )
        .map_err(|e| e.to_string())?;
    let edges = stmt
        .query_map([map_id], |row| {
            Ok(MindmapEdge {
                id: row.get(0)?,
                map_id: row.get(1)?,
                from_id: row.get(2)?,
                to_id: row.get(3)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(edges)
}

pub fn add_mindmap_edge(
    conn: &Connection,
    map_id: i64,
    from_id: i64,
    to_id: i64,
) -> Result<MindmapEdge, String> {
    // 不允许自连
    if from_id == to_id {
        return Err("不能连接到自身".into());
    }
    // 避免重复连线
    let dup: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM mindmap_edges WHERE map_id = ?1 AND from_id = ?2 AND to_id = ?3",
            rusqlite::params![map_id, from_id, to_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if dup > 0 {
        return Err("已存在该连线".into());
    }
    conn.execute(
        "INSERT INTO mindmap_edges (map_id, from_id, to_id) VALUES (?1, ?2, ?3)",
        rusqlite::params![map_id, from_id, to_id],
    )
    .map_err(|e| e.to_string())?;
    let id = conn.last_insert_rowid();
    Ok(MindmapEdge {
        id,
        map_id,
        from_id,
        to_id,
    })
}

pub fn delete_mindmap_edge(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute(
        "DELETE FROM mindmap_edges WHERE id = ?1",
        rusqlite::params![id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

// ---------- 思维节点图片 ----------

/// 列出整张导图下所有节点的图片（一次查询，前端按 node_id 分组），
/// 避免为每个节点各发一次 IPC。
pub fn list_map_node_images(
    conn: &Connection,
    map_id: i64,
) -> Result<Vec<MindmapNodeImage>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT i.id, i.node_id, i.file_name, i.file_path, i.created_at
             FROM mindmap_node_images i
             JOIN mindmap_nodes n ON n.id = i.node_id
             WHERE n.map_id = ?1 ORDER BY i.id ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([map_id], |row| {
            Ok(MindmapNodeImage {
                id: row.get(0)?,
                node_id: row.get(1)?,
                file_name: row.get(2)?,
                file_path: row.get(3)?,
                created_at: row.get(4)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

/// 保存一张思维节点图片：先落盘到 images/mindmap/<node_id>/，再写库。
/// 与 save_image 同样的失败回收策略：写库失败就删掉刚落盘的文件。
pub fn save_mindmap_node_image(
    conn: &Connection,
    data_dir: &Path,
    node_id: i64,
    file_name: &str,
    data: &[u8],
) -> Result<MindmapNodeImage, String> {
    if data.is_empty() {
        return Err("图片数据为空".into());
    }
    let rel = format!("mindmap/{}/{}", node_id, file_name);
    let abs = images_root(data_dir).join(&rel);
    std::fs::create_dir_all(abs.parent().ok_or("图片目录异常")?)
        .map_err(|e| format!("无法创建图片目录: {e}"))?;
    std::fs::write(&abs, data).map_err(|e| format!("无法保存图片: {e}"))?;

    let now = now_millis();
    let result = conn.execute(
        "INSERT INTO mindmap_node_images (node_id, file_name, file_path, created_at)
         VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![node_id, file_name, rel, now],
    );
    match result {
        Ok(_) => Ok(MindmapNodeImage {
            id: conn.last_insert_rowid(),
            node_id,
            file_name: file_name.to_string(),
            file_path: rel,
            created_at: now,
        }),
        Err(e) => {
            let _ = std::fs::remove_file(&abs);
            Err(e.to_string())
        }
    }
}

/// 删除一张图片记录，返回其相对路径（调用方据此删物理文件）。
pub fn delete_mindmap_node_image(conn: &Connection, id: i64) -> Result<String, String> {
    let rel: String = conn
        .query_row(
            "SELECT file_path FROM mindmap_node_images WHERE id = ?1",
            rusqlite::params![id],
            |r| r.get(0),
        )
        .map_err(|_| "图片不存在".to_string())?;
    conn.execute(
        "DELETE FROM mindmap_node_images WHERE id = ?1",
        rusqlite::params![id],
    )
    .map_err(|e| e.to_string())?;
    Ok(rel)
}

/// 删除某个节点下所有图片记录，返回所有相对路径（用于删节点时清理文件）。
pub fn delete_node_images(conn: &Connection, node_id: i64) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare("SELECT file_path FROM mindmap_node_images WHERE node_id = ?1")
        .map_err(|e| e.to_string())?;
    let rels = stmt
        .query_map([node_id], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    conn.execute(
        "DELETE FROM mindmap_node_images WHERE node_id = ?1",
        rusqlite::params![node_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(rels)
}

/// 读取思维节点图片的原始字节（按相对路径定位，带目录穿越防护）。
pub fn read_mindmap_node_image(data_dir: &Path, file_path: &str) -> Result<Vec<u8>, String> {
    let abs = images_root(data_dir).join(file_path);
    let abs_canonical = abs.canonicalize().map_err(|e| format!("图片不存在: {e}"))?;
    let base = mindmap_image_root(data_dir)
        .canonicalize()
        .map_err(|e| format!("图片目录不存在: {e}"))?;
    if !abs_canonical.starts_with(&base) {
        return Err("非法的图片路径".into());
    }
    std::fs::read(&abs_canonical).map_err(|e| format!("无法读取图片: {e}"))
}

// ---------- 图片墙 ----------

/// 图片文件统一归档在 <app_data>/images/<folder_id>/ 下，与数据库同级，
/// 便于「用系统文件管理器打开数据目录」时一并备份/迁移。
pub fn images_root(data_dir: &Path) -> PathBuf {
    data_dir.join("images")
}

pub fn folder_image_dir(data_dir: &Path, folder_id: i64) -> PathBuf {
    images_root(data_dir).join(folder_id.to_string())
}

/// 思维节点图片的根目录：images/mindmap/。与图片夹目录平级，互不混淆。
pub fn mindmap_image_root(data_dir: &Path) -> PathBuf {
    images_root(data_dir).join("mindmap")
}

/// 单个思维节点的图片目录：images/mindmap/<node_id>/
pub fn mindmap_image_dir(data_dir: &Path, node_id: i64) -> PathBuf {
    mindmap_image_root(data_dir).join(node_id.to_string())
}

pub fn list_image_folders(conn: &Connection) -> Result<Vec<ImageFolder>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT f.id, f.name, f.created_at, f.pan_x, f.pan_y, f.zoom,
                    (SELECT COUNT(*) FROM image_items i WHERE i.folder_id = f.id) AS total
             FROM image_folders f ORDER BY f.created_at ASC, f.id ASC",
        )
        .map_err(|e| e.to_string())?;
    let folders = stmt
        .query_map([], |row| {
            Ok(ImageFolder {
                id: row.get(0)?,
                name: row.get(1)?,
                created_at: row.get(2)?,
                pan_x: row.get(3)?,
                pan_y: row.get(4)?,
                zoom: row.get(5)?,
                total: row.get(6)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(folders)
}

pub fn create_image_folder(conn: &Connection, name: &str) -> Result<ImageFolder, String> {
    let name = if name.trim().is_empty() {
        "未命名图片夹".to_string()
    } else {
        name.trim().to_string()
    };
    let now = now_millis();
    conn.execute(
        "INSERT INTO image_folders (name, created_at) VALUES (?1, ?2)",
        rusqlite::params![name, now],
    )
    .map_err(|e| e.to_string())?;
    let id = conn.last_insert_rowid();
    Ok(ImageFolder {
        id,
        name,
        created_at: now,
        pan_x: 40.0,
        pan_y: 40.0,
        zoom: 1.0,
        total: 0,
    })
}

pub fn rename_image_folder(conn: &Connection, id: i64, name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("名称不能为空".into());
    }
    conn.execute(
        "UPDATE image_folders SET name = ?1 WHERE id = ?2",
        rusqlite::params![name, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn update_image_folder_view(
    conn: &Connection,
    id: i64,
    pan_x: f64,
    pan_y: f64,
    zoom: f64,
) -> Result<(), String> {
    conn.execute(
        "UPDATE image_folders SET pan_x = ?1, pan_y = ?2, zoom = ?3 WHERE id = ?4",
        rusqlite::params![pan_x, pan_y, zoom, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn delete_image_folder(conn: &Connection, id: i64) -> Result<(), String> {
    // image_items 依赖 ON DELETE CASCADE 自动清理数据库记录；
    // 物理图片文件由调用方（lib.rs 命令）删除对应目录。
    conn.execute(
        "DELETE FROM image_folders WHERE id = ?1",
        rusqlite::params![id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 保存一张上传的图片：先落盘到 <app_data>/images/<folder_id>/，再写数据库记录。
/// 落盘失败时不会留下孤儿数据库行；写库失败时会删掉刚写入的文件。
pub fn save_image(
    conn: &Connection,
    data_dir: &Path,
    folder_id: i64,
    file_name: &str,
    title: &str,
    data: &[u8],
) -> Result<ImageItem, String> {
    if data.is_empty() {
        return Err("图片数据为空".into());
    }
    let rel = format!("{}/{}", folder_id, file_name);
    let abs = images_root(data_dir).join(&rel);
    std::fs::create_dir_all(abs.parent().ok_or("图片目录异常")?)
        .map_err(|e| format!("无法创建图片目录: {e}"))?;
    std::fs::write(&abs, data).map_err(|e| format!("无法保存图片: {e}"))?;

    let now = now_millis();
    let title = title.trim().to_string();
    let result = conn
        .execute(
            "INSERT INTO image_items (folder_id, file_name, file_path, title, x, y, width, height, created_at, z)
             VALUES (?1, ?2, ?3, ?4, 0, 0, 0, 0, ?5, 0)",
            rusqlite::params![folder_id, file_name, rel, title, now],
        )
        .map_err(|e| e.to_string());
    match result {
        Ok(_) => Ok(ImageItem {
            id: conn.last_insert_rowid(),
            folder_id,
            file_name: file_name.to_string(),
            file_path: rel,
            title,
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
            created_at: now,
            z: 0,
        }),
        Err(e) => {
            // 写库失败，回收刚落盘的文件，避免出现无记录的文件
            let _ = std::fs::remove_file(&abs);
            Err(e)
        }
    }
}

pub fn list_image_items(conn: &Connection, folder_id: i64) -> Result<Vec<ImageItem>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, folder_id, file_name, file_path, title, x, y, width, height, created_at, z
             FROM image_items WHERE folder_id = ?1 ORDER BY id ASC",
        )
        .map_err(|e| e.to_string())?;
    let items = stmt
        .query_map([folder_id], |row| {
            Ok(ImageItem {
                id: row.get(0)?,
                folder_id: row.get(1)?,
                file_name: row.get(2)?,
                file_path: row.get(3)?,
                title: row.get(4)?,
                x: row.get(5)?,
                y: row.get(6)?,
                width: row.get(7)?,
                height: row.get(8)?,
                created_at: row.get(9)?,
                z: row.get(10)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(items)
}

pub fn update_image_item(
    conn: &Connection,
    id: i64,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    title: &str,
    z: i64,
) -> Result<(), String> {
    conn.execute(
        "UPDATE image_items SET x = ?1, y = ?2, width = ?3, height = ?4, title = ?5, z = ?6 WHERE id = ?7",
        rusqlite::params![x, y, width, height, title, z, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn delete_image_item(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute(
        "DELETE FROM image_items WHERE id = ?1",
        rusqlite::params![id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 读取单张图片的原始字节（按记录里的相对路径定位）。
pub fn read_image_file(
    data_dir: &Path,
    folder_id: i64,
    file_path: &str,
) -> Result<Vec<u8>, String> {
    let abs = images_root(data_dir).join(file_path);
    // 目录穿越防护：相对路径必须落在该夹的子目录下
    let abs_canonical = abs.canonicalize().map_err(|e| format!("图片不存在: {e}"))?;
    let base = folder_image_dir(data_dir, folder_id)
        .canonicalize()
        .map_err(|e| format!("图片目录不存在: {e}"))?;
    if !abs_canonical.starts_with(&base) {
        return Err("非法的图片路径".into());
    }
    std::fs::read(&abs_canonical).map_err(|e| format!("无法读取图片: {e}"))
}

pub fn now_millis() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
