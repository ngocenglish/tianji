use crate::config::tianji_data_dir;
use chrono::Utc;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryFact {
    pub key: String,
    pub value: String,
    pub category: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutineStep {
    pub tool: String,
    pub args: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutineDef {
    pub id: String,
    pub name: String,
    pub triggers: Vec<String>,
    pub steps: Vec<RoutineStep>,
    pub reply_zh: String,
    pub reply_vi: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TelemetrySummary {
    pub turns: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_stt_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_stt_engine: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_llm_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_llm_engine: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_total_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_tool_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avg_total_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryOverview {
    pub fact_count: usize,
    pub routine_names: Vec<String>,
    pub cdp_connected: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cdp_url: Option<String>,
    pub extension_connected: bool,
}

pub fn default_routines() -> Vec<RoutineDef> {
    vec![
        RoutineDef {
            id: "work_mode".into(),
            name: "Chế độ làm việc".into(),
            triggers: vec![
                "vào chế độ làm việc".into(),
                "chế độ làm việc".into(),
                "bắt đầu làm việc".into(),
                "bật chế độ code".into(),
            ],
            steps: vec![
                RoutineStep {
                    tool: "open_application".into(),
                    args: serde_json::json!({"app_name": "vscode"}),
                },
                RoutineStep {
                    tool: "open_application".into(),
                    args: serde_json::json!({"app_name": "chrome"}),
                },
                RoutineStep {
                    tool: "play_youtube".into(),
                    args: serde_json::json!({"query": "nhạc không lời cổ phong tập trung làm việc", "index": 1}),
                },
            ],
            reply_zh: "谨遵主命，已为开启专注工作阵法。".into(),
            reply_vi: "Tuân lệnh chủ nhân, đã mở chế độ làm việc tập trung (VS Code, Chrome, nhạc cổ phong).".into(),
        },
        RoutineDef {
            id: "relax_mode".into(),
            name: "Chế độ thư giãn".into(),
            triggers: vec![
                "vào chế độ thư giãn".into(),
                "chế độ thư giãn".into(),
                "nghỉ ngơi nghe nhạc".into(),
                "chế độ nghỉ ngơi".into(),
            ],
            steps: vec![
                RoutineStep {
                    tool: "set_volume".into(),
                    args: serde_json::json!({"action": "down", "steps": 2}),
                },
                RoutineStep {
                    tool: "play_youtube".into(),
                    args: serde_json::json!({"query": "nhạc cổ phong thư giãn êm dịu", "index": 1}),
                },
            ],
            reply_zh: "已为主人备好清音雅乐，请安心休憩。".into(),
            reply_vi: "Đã chuẩn bị nhạc cổ phong êm dịu cho chủ nhân thư giãn.".into(),
        },
        RoutineDef {
            id: "clean_desktop".into(),
            name: "Dọn gọn màn hình".into(),
            triggers: vec![
                "dọn gọn màn hình".into(),
                "thu gọn tất cả cửa sổ".into(),
                "ẩn hết cửa sổ".into(),
                "về màn hình chính".into(),
            ],
            steps: vec![RoutineStep {
                tool: "keyboard_action".into(),
                args: serde_json::json!({"action": "press_keys", "keys": "win+d"}),
            }],
            reply_zh: "已为主人收拢诸窗，清净桌面。".into(),
            reply_vi: "Đã thu gọn tất cả cửa sổ về màn hình chính.".into(),
        },
    ]
}

pub fn normalize_vn(input: &str) -> String {
    let lower = input.to_lowercase().replace('đ', "d");
    let mut out = String::with_capacity(lower.len());
    for ch in lower.chars() {
        let mapped = match ch {
            'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ'
            | 'ấ' | 'ẩ' | 'ẫ' | 'ậ' => 'a',
            'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' => 'e',
            'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' => 'i',
            'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ'
            | 'ớ' | 'ở' | 'ỡ' | 'ợ' => 'o',
            'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' => 'u',
            'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' => 'y',
            c if c.is_ascii_alphanumeric() || c.is_whitespace() => c,
            _ => ' ',
        };
        out.push(mapped);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub struct Database {
    conn: Mutex<Connection>,
    last_stt: Mutex<Option<(u64, String)>>,
}

impl Database {
    pub fn open_default() -> Result<Self, String> {
        let dir = tianji_data_dir();
        fs::create_dir_all(&dir).map_err(|e| format!("Failed to create data dir: {e}"))?;
        let db_path = dir.join("tianji.db");
        let legacy_json = dir.join("memory.json");
        let db = Self::open_path(db_path)?;
        db.seed_default_routines()?;
        db.migrate_legacy_json(&legacy_json)?;
        Ok(db)
    }

    pub fn open_path(path: PathBuf) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(|e| format!("SQLite open error: {e}"))?;
        let db = Self {
            conn: Mutex::new(conn),
            last_stt: Mutex::new(None),
        };
        db.init_schema()?;
        Ok(db)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory().map_err(|e| format!("SQLite mem error: {e}"))?;
        let db = Self {
            conn: Mutex::new(conn),
            last_stt: Mutex::new(None),
        };
        db.init_schema()?;
        db.seed_default_routines()?;
        Ok(db)
    }

    fn init_schema(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned")?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             CREATE TABLE IF NOT EXISTS memories (
                 key TEXT PRIMARY KEY,
                 value TEXT NOT NULL,
                 category TEXT NOT NULL DEFAULT 'general',
                 updated_at TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS routines (
                 name TEXT PRIMARY KEY,
                 description TEXT NOT NULL,
                 steps_json TEXT NOT NULL,
                 updated_at TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS telemetry_turns (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 created_at TEXT NOT NULL,
                 stt_ms INTEGER,
                 stt_engine TEXT,
                 llm_ms INTEGER,
                 llm_engine TEXT,
                 total_ms INTEGER,
                 tool_count INTEGER
             );
             CREATE TABLE IF NOT EXISTS audit_log (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 created_at TEXT NOT NULL,
                 tool_name TEXT NOT NULL,
                 args_summary TEXT NOT NULL,
                 ok INTEGER NOT NULL,
                 detail TEXT
             );",
        )
        .map_err(|e| format!("SQLite schema error: {e}"))
    }

    fn seed_default_routines(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned")?;
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM routines", [], |r| r.get(0))
            .unwrap_or(0);
        if count > 0 {
            return Ok(());
        }
        let now = Utc::now().to_rfc3339();
        for r in default_routines() {
            let steps_json = serde_json::to_string(&r).unwrap_or_else(|_| "{}".into());
            conn.execute(
                "INSERT OR IGNORE INTO routines (name, description, steps_json, updated_at) VALUES (?1, ?2, ?3, ?4)",
                params![r.id, r.name, steps_json, now],
            )
            .map_err(|e| format!("Seed routine error: {e}"))?;
        }
        Ok(())
    }

    fn migrate_legacy_json(&self, path: &PathBuf) -> Result<(), String> {
        if !path.exists() {
            return Ok(());
        }
        let fact_count = self.list_memories(5).map(|v| v.len()).unwrap_or(0);
        if fact_count > 0 {
            return Ok(());
        }
        let Ok(raw) = fs::read_to_string(path) else {
            return Ok(());
        };
        let Ok(val) = serde_json::from_str::<Value>(&raw) else {
            return Ok(());
        };
        if let Some(facts) = val.get("facts").and_then(|v| v.as_array()) {
            for f in facts {
                let key = f.get("key").and_then(|v| v.as_str()).unwrap_or("").trim();
                let value = f.get("value").and_then(|v| v.as_str()).unwrap_or("").trim();
                let cat = f.get("category").and_then(|v| v.as_str()).unwrap_or("preference");
                if !key.is_empty() && !value.is_empty() {
                    let _ = self.remember_fact(key, value, cat);
                }
            }
        }
        Ok(())
    }

    pub fn remember_fact(&self, key: &str, value: &str, category: &str) -> Result<MemoryFact, String> {
        let k = key.trim();
        let v = value.trim();
        if k.is_empty() || v.is_empty() {
            return Err("Thiếu key hoặc value để ghi nhớ.".into());
        }
        let cat = if category.trim().is_empty() {
            "preference"
        } else {
            category.trim()
        };
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned")?;
        conn.execute(
            "INSERT INTO memories (key, value, category, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value, category=excluded.category, updated_at=excluded.updated_at",
            params![k, v, cat, now],
        )
        .map_err(|e| format!("SQLite remember_fact error: {e}"))?;
        Ok(MemoryFact {
            key: k.to_string(),
            value: v.to_string(),
            category: cat.to_string(),
            updated_at: now,
        })
    }

    pub fn list_memories(&self, limit: usize) -> Result<Vec<MemoryFact>, String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned")?;
        let mut stmt = conn
            .prepare("SELECT key, value, category, updated_at FROM memories ORDER BY updated_at DESC LIMIT ?1")
            .map_err(|e| format!("SQLite list_memories error: {e}"))?;
        let rows = stmt
            .query_map(params![limit as i64], |r| {
                Ok(MemoryFact {
                    key: r.get(0)?,
                    value: r.get(1)?,
                    category: r.get(2)?,
                    updated_at: r.get(3)?,
                })
            })
            .map_err(|e| format!("SQLite query error: {e}"))?;
        let mut out = Vec::new();
        for row in rows.flatten() {
            out.push(row);
        }
        Ok(out)
    }

    pub fn recall_memories(&self, query: &str) -> Result<Vec<MemoryFact>, String> {
        let all = self.list_memories(120)?;
        let nq = normalize_vn(query);
        if nq.is_empty() {
            return Ok(all.into_iter().take(25).collect());
        }
        Ok(all
            .into_iter()
            .filter(|f| {
                normalize_vn(&format!("{} {} {}", f.key, f.value, f.category)).contains(&nq)
            })
            .collect())
    }

    pub fn save_routine(&self, mut routine: RoutineDef) -> Result<RoutineDef, String> {
        if routine.id.trim().is_empty() {
            routine.id = normalize_vn(&routine.name).replace(' ', "_");
        }
        if routine.id.is_empty() || routine.name.trim().is_empty() || routine.steps.is_empty() {
            return Err("Routine cần có tên, triggers và ít nhất 1 bước thực thi.".into());
        }
        let now = Utc::now().to_rfc3339();
        let json = serde_json::to_string(&routine).map_err(|e| e.to_string())?;
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned")?;
        conn.execute(
            "INSERT INTO routines (name, description, steps_json, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(name) DO UPDATE SET description=excluded.description, steps_json=excluded.steps_json, updated_at=excluded.updated_at",
            params![routine.id, routine.name, json, now],
        )
        .map_err(|e| format!("SQLite save_routine error: {e}"))?;
        Ok(routine)
    }

    pub fn list_routines(&self) -> Result<Vec<RoutineDef>, String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned")?;
        let mut stmt = conn
            .prepare("SELECT steps_json FROM routines ORDER BY updated_at ASC")
            .map_err(|e| format!("SQLite list_routines error: {e}"))?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| format!("SQLite query error: {e}"))?;
        let mut out = Vec::new();
        for row in rows.flatten() {
            if let Ok(def) = serde_json::from_str::<RoutineDef>(&row) {
                out.push(def);
            }
        }
        if out.is_empty() {
            return Ok(default_routines());
        }
        Ok(out)
    }

    pub fn get_routine(&self, id_or_name: &str) -> Result<Option<RoutineDef>, String> {
        let target = normalize_vn(id_or_name);
        let list = self.list_routines()?;
        Ok(list.into_iter().find(|r| {
            normalize_vn(&r.id) == target
                || normalize_vn(&r.name) == target
                || r.triggers.iter().any(|t| normalize_vn(t) == target)
        }))
    }

    pub fn find_matching_routine(&self, user_text: &str) -> Option<RoutineDef> {
        let norm = normalize_vn(user_text);
        if norm.is_empty() {
            return None;
        }
        let routines = self.list_routines().ok()?;
        for r in routines {
            for trig in &r.triggers {
                let nt = normalize_vn(trig);
                if !nt.is_empty() && (norm == nt || norm.contains(&nt)) {
                    return Some(r);
                }
            }
        }
        None
    }

    pub fn format_memories_for_prompt(&self) -> String {
        let facts = self.list_memories(20).unwrap_or_default();
        let routines = self.list_routines().unwrap_or_default();
        let mut lines = Vec::new();
        if !facts.is_empty() {
            lines.push("Ký ức dài hạn về chủ nhân:".to_string());
            for f in &facts {
                lines.push(format!("- [{}] {}: {}", f.category, f.key, f.value));
            }
        }
        if !routines.is_empty() {
            let names: Vec<String> = routines
                .iter()
                .map(|r| format!("{} (id: {})", r.name, r.id))
                .collect();
            lines.push(format!("Các thói quen/macro đã lưu: {}.", names.join(", ")));
        }
        lines.join("\n")
    }

    pub fn record_stt_latency(&self, stt_ms: u64, engine: &str) {
        if let Ok(mut guard) = self.last_stt.lock() {
            *guard = Some((stt_ms, engine.to_string()));
        }
    }

    pub fn record_turn(&self, llm_ms: u64, llm_engine: &str, tool_count: usize) -> TelemetrySummary {
        let (stt_ms, stt_engine) = self
            .last_stt
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .map(|(ms, eng)| (Some(ms), Some(eng)))
            .unwrap_or((None, None));
        let total_ms = stt_ms.unwrap_or(0) + llm_ms;
        let now = Utc::now().to_rfc3339();
        if let Ok(conn) = self.conn.lock() {
            let _ = conn.execute(
                "INSERT INTO telemetry_turns (created_at, stt_ms, stt_engine, llm_ms, llm_engine, total_ms, tool_count)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    now,
                    stt_ms.map(|v| v as i64),
                    stt_engine,
                    llm_ms as i64,
                    llm_engine,
                    total_ms as i64,
                    tool_count as i64
                ],
            );
        }
        self.get_telemetry_summary()
    }

    pub fn get_telemetry_summary(&self) -> TelemetrySummary {
        let Ok(conn) = self.conn.lock() else {
            return TelemetrySummary::default();
        };
        let turns: i64 = conn
            .query_row("SELECT COUNT(*) FROM telemetry_turns", [], |r| r.get(0))
            .unwrap_or(0);
        let avg_total: Option<f64> = conn
            .query_row(
                "SELECT AVG(total_ms) FROM (SELECT total_ms FROM telemetry_turns ORDER BY id DESC LIMIT 20)",
                [],
                |r| r.get(0),
            )
            .ok();
        let last = conn.query_row(
            "SELECT stt_ms, stt_engine, llm_ms, llm_engine, total_ms, tool_count FROM telemetry_turns ORDER BY id DESC LIMIT 1",
            [],
            |r| {
                Ok((
                    r.get::<_, Option<i64>>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                    r.get::<_, Option<i64>>(5)?,
                ))
            },
        );
        let mut summary = TelemetrySummary {
            turns: turns.max(0) as usize,
            avg_total_ms: avg_total.map(|v| v.round() as u64),
            ..Default::default()
        };
        if let Ok((sm, se, lm, le, tm, tc)) = last {
            summary.last_stt_ms = sm.map(|v| v.max(0) as u64);
            summary.last_stt_engine = se;
            summary.last_llm_ms = lm.map(|v| v.max(0) as u64);
            summary.last_llm_engine = le;
            summary.last_total_ms = tm.map(|v| v.max(0) as u64);
            summary.last_tool_count = tc.map(|v| v.max(0) as usize);
        }
        summary
    }

    pub fn log_audit(&self, tool_name: &str, args_summary: &str, ok: bool, detail: &str) {
        let now = Utc::now().to_rfc3339();
        if let Ok(conn) = self.conn.lock() {
            let truncated: String = detail.chars().take(300).collect();
            let args_tr: String = args_summary.chars().take(300).collect();
            let _ = conn.execute(
                "INSERT INTO audit_log (created_at, tool_name, args_summary, ok, detail) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![now, tool_name, args_tr, if ok { 1 } else { 0 }, truncated],
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sqlite_memory_routines_and_telemetry() {
        let db = Database::open_in_memory().unwrap();
        assert!(db.list_routines().unwrap().len() >= 3);

        db.remember_fact("nhac_yeu_thich", "nhạc cổ phong tiêu sáo", "preference")
            .unwrap();
        let found = db.recall_memories("co phong").unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].key, "nhac_yeu_thich");

        assert!(db.find_matching_routine("Tiểu Cơ vào chế độ làm việc").is_some());

        db.record_stt_latency(620, "gemini-3.5-flash-lite");
        let sum = db.record_turn(1180, "qwen3.8-27b-instruct", 2);
        assert_eq!(sum.turns, 1);
        assert_eq!(sum.last_stt_ms, Some(620));
        assert_eq!(sum.last_llm_ms, Some(1180));
        assert_eq!(sum.last_total_ms, Some(1800));
        assert_eq!(sum.last_tool_count, Some(2));
        db.log_audit("open_application", "{}", true, "opened chrome");
    }
}
